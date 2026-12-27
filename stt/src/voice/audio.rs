use std::{
    collections::{HashMap, VecDeque},
    fs::{self, File},
    io::{Seek, SeekFrom, Write},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use dashmap::DashMap;
use opus2::{Channels as OpusChannels, Decoder as OpusDecoder};
use serenity::all::{GuildId, UserId};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::{config::AudioConfig, logger::SessionLogger, voice::receiver::RawTickEvent};

const MAX_UNRESOLVED_TICKS: usize = 50;
const PRE_ROLL_TICKS: usize = 2;
const SILENCE_TICK_INTERVAL: Duration = Duration::from_millis(20);
const PACKET_SILENCE_GAP: Duration = Duration::from_millis(40);
const MAX_PLC_PACKETS: u16 = 3;
const MAX_OPUS_DURATION_MS: usize = 120;

#[derive(Debug, Clone)]
pub enum AudioEvent {
    Frame {
        user_id: UserId,
        pcm_le: Vec<u8>,
        is_speech: bool,
    },
    SpeechStopped {
        user_id: UserId,
    },
    ClientDisconnect {
        user_id: UserId,
    },
}

pub fn compute_rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = s as f64;
            v * v
        })
        .sum();
    (sum_sq / samples.len() as f64).sqrt() as f32
}

pub fn samples_to_le_bytes(samples: &[i16]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for &sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

struct UnresolvedSsrcBuffer {
    frames: VecDeque<Vec<i16>>,
    age_ticks: usize,
}

impl UnresolvedSsrcBuffer {
    fn new() -> Self {
        Self {
            frames: VecDeque::with_capacity(MAX_UNRESOLVED_TICKS),
            age_ticks: 0,
        }
    }

    fn push(&mut self, pcm: Vec<i16>) {
        if self.frames.len() >= MAX_UNRESOLVED_TICKS {
            self.frames.pop_front();
        }
        self.frames.push_back(pcm);
    }
}

struct SsrcDecoder {
    decoder: OpusDecoder,
    last_seq: Option<u16>,
    decode_buf: Vec<i16>,
    error_count: u64,
}

impl SsrcDecoder {
    fn new(sample_rate: u32) -> Result<Self, opus2::Error> {
        let max_samples = (sample_rate as usize * MAX_OPUS_DURATION_MS) / 1000;
        Ok(Self {
            decoder: OpusDecoder::new(sample_rate, OpusChannels::Mono)?,
            last_seq: None,
            decode_buf: vec![0; max_samples],
            error_count: 0,
        })
    }

    fn decode_packet(
        &mut self,
        ssrc: u32,
        seq: u16,
        opus_data: &[u8],
        tick_samples: usize,
        logger: &SessionLogger,
    ) -> Option<Vec<i16>> {
        let mut out = Vec::new();

        if let Some(prev) = self.last_seq {
            let diff = seq.wrapping_sub(prev) as i16;
            if diff <= 0 && diff > -50 {
                return None;
            }
            if diff > 1 && (diff as u16) <= MAX_PLC_PACKETS + 1 {
                let missed = (diff - 1) as usize;
                let plc_len = tick_samples.min(self.decode_buf.len());
                for _ in 0..missed {
                    if let Ok(n) = self
                        .decoder
                        .decode(&[], &mut self.decode_buf[..plc_len], false)
                    {
                        out.extend_from_slice(&self.decode_buf[..n]);
                    }
                }
            }
        }
        self.last_seq = Some(seq);

        match self.decoder.decode(opus_data, &mut self.decode_buf, false) {
            Ok(decoded_len) if decoded_len > 0 => {
                out.extend_from_slice(&self.decode_buf[..decoded_len]);
                Some(out)
            }
            Ok(_) => None,
            Err(err) => {
                self.error_count += 1;
                if self.error_count == 1 || self.error_count.is_multiple_of(50) {
                    logger.error(
                        "opus_decode",
                        format!(
                            "ssrc={ssrc} seq={seq} len={} error_count={}: {err}",
                            opus_data.len(),
                            self.error_count
                        ),
                    );
                }
                None
            }
        }
    }
}

struct WavDumper {
    file: File,
    data_bytes: u32,
}

impl WavDumper {
    fn create(guild_id: GuildId, user_id: UserId, sample_rate: u32) -> std::io::Result<Self> {
        let dir = PathBuf::from("debug_pcm");
        fs::create_dir_all(&dir)?;

        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let path = dir.join(format!("guild_{guild_id}_user_{user_id}_{ts}.wav"));
        let mut file = File::create(&path)?;
        write_wav_header(&mut file, sample_rate, 0)?;

        Ok(Self {
            file,
            data_bytes: 0,
        })
    }

    fn write_pcm(&mut self, pcm_le: &[u8]) {
        if self.file.write_all(pcm_le).is_err() {
            return;
        }
        self.data_bytes = self.data_bytes.saturating_add(pcm_le.len() as u32);
    }

    fn finalize(&mut self, sample_rate: u32) {
        if self.file.seek(SeekFrom::Start(0)).is_ok() {
            let _ = write_wav_header(&mut self.file, sample_rate, self.data_bytes);
            let _ = self.file.flush();
        }
    }
}

fn write_wav_header(file: &mut File, sample_rate: u32, data_bytes: u32) -> std::io::Result<()> {
    const NUM_CHANNELS: u16 = 1;
    const BITS_PER_SAMPLE: u16 = 16;
    let byte_rate = sample_rate * NUM_CHANNELS as u32 * (BITS_PER_SAMPLE as u32 / 8);
    const BLOCK_ALIGN: u16 = NUM_CHANNELS * (BITS_PER_SAMPLE / 8);
    let riff_size = 36_u32.saturating_add(data_bytes);

    file.write_all(b"RIFF")?;
    file.write_all(&riff_size.to_le_bytes())?;
    file.write_all(b"WAVE")?;
    file.write_all(b"fmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&NUM_CHANNELS.to_le_bytes())?;
    file.write_all(&sample_rate.to_le_bytes())?;
    file.write_all(&byte_rate.to_le_bytes())?;
    file.write_all(&BLOCK_ALIGN.to_le_bytes())?;
    file.write_all(&BITS_PER_SAMPLE.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&data_bytes.to_le_bytes())?;
    Ok(())
}

struct SpeakerBuffer {
    pcm: Vec<i16>,
    pre_roll: VecDeque<Vec<i16>>,
    is_speaking: bool,
    frame_has_speech: bool,
    trailing_silence_remaining: usize,
    last_packet_at: Instant,
    dumper: Option<WavDumper>,
}

impl SpeakerBuffer {
    fn new(frame_samples: usize, dumper: Option<WavDumper>) -> Self {
        Self {
            pcm: Vec::with_capacity(frame_samples * 2),
            pre_roll: VecDeque::with_capacity(PRE_ROLL_TICKS),
            is_speaking: false,
            frame_has_speech: false,
            trailing_silence_remaining: 0,
            last_packet_at: Instant::now(),
            dumper,
        }
    }

    fn push_pre_roll(&mut self, samples: &[i16]) {
        if self.pre_roll.len() >= PRE_ROLL_TICKS {
            self.pre_roll.pop_front();
        }
        self.pre_roll.push_back(samples.to_vec());
    }
}

pub struct FrameAggregator {
    guild_id: GuildId,
    config: AudioConfig,
    ssrc_map: Arc<DashMap<u32, UserId>>,
    logger: Arc<SessionLogger>,
    decoders: HashMap<u32, SsrcDecoder>,
    speakers: HashMap<UserId, SpeakerBuffer>,
    unresolved: HashMap<u32, UnresolvedSsrcBuffer>,
}

impl FrameAggregator {
    pub fn new(
        guild_id: GuildId,
        config: AudioConfig,
        ssrc_map: Arc<DashMap<u32, UserId>>,
        logger: Arc<SessionLogger>,
    ) -> Self {
        Self {
            guild_id,
            config,
            ssrc_map,
            logger,
            decoders: HashMap::new(),
            speakers: HashMap::new(),
            unresolved: HashMap::new(),
        }
    }

    pub async fn run(
        mut self,
        mut raw_rx: mpsc::Receiver<RawTickEvent>,
        audio_tx: mpsc::Sender<AudioEvent>,
        cancel_token: CancellationToken,
    ) {
        let mut silence_ticker = tokio::time::interval(SILENCE_TICK_INTERVAL);
        silence_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                biased;
                _ = cancel_token.cancelled() => {
                    break;
                }
                maybe_evt = raw_rx.recv() => {
                    let Some(evt) = maybe_evt else {
                        break;
                    };
                    let mut out = Vec::new();
                    self.process_event(evt, &mut out);
                    for audio_evt in out {
                        if audio_tx.send(audio_evt).await.is_err() {
                            self.finalize_dumpers();
                            return;
                        }
                    }
                }
                _ = silence_ticker.tick() => {
                    let mut out = Vec::new();
                    self.process_silence_tick(Instant::now(), &mut out);
                    for audio_evt in out {
                        if audio_tx.send(audio_evt).await.is_err() {
                            self.finalize_dumpers();
                            return;
                        }
                    }
                }
            }
        }

        let mut final_events = Vec::new();
        let user_ids: Vec<UserId> = self.speakers.keys().copied().collect();
        for user_id in user_ids {
            self.flush_residual(user_id, &mut final_events);
        }
        for audio_evt in final_events {
            let _ = audio_tx.send(audio_evt).await;
        }
        self.finalize_dumpers();
    }

    pub fn process_event(&mut self, event: RawTickEvent, out: &mut Vec<AudioEvent>) {
        match event {
            RawTickEvent::SpeakingStateUpdate { ssrc, user_id } => {
                self.ssrc_map.insert(ssrc, user_id);
                if let Some(buffered) = self.unresolved.remove(&ssrc) {
                    for frame in buffered.frames {
                        self.ingest_speaker_tick(user_id, &frame, out);
                    }
                }
            }
            RawTickEvent::RtpPacket {
                ssrc,
                seq,
                opus_data,
            } => {
                let sample_rate = self.config.target_sample_rate;
                let tick_samples = self.config.tick_samples();
                let decoder = match self.decoders.entry(ssrc) {
                    std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        match SsrcDecoder::new(sample_rate) {
                            Ok(dec) => entry.insert(dec),
                            Err(err) => {
                                self.logger.error(
                                    "opus_decode",
                                    format!(
                                        "failed to create Opus decoder for ssrc={ssrc} rate={sample_rate}: {err}"
                                    ),
                                );
                                return;
                            }
                        }
                    }
                };

                let Some(pcm) =
                    decoder.decode_packet(ssrc, seq, &opus_data, tick_samples, &self.logger)
                else {
                    return;
                };

                if let Some(user_id) = self.ssrc_map.get(&ssrc).map(|v| *v) {
                    if let Some(buffered) = self.unresolved.remove(&ssrc) {
                        for frame in buffered.frames {
                            self.ingest_speaker_tick(user_id, &frame, out);
                        }
                    }
                    self.ingest_speaker_tick(user_id, &pcm, out);
                } else {
                    let entry = self
                        .unresolved
                        .entry(ssrc)
                        .or_insert_with(UnresolvedSsrcBuffer::new);
                    entry.push(pcm);
                }
            }
            RawTickEvent::ClientDisconnect { user_id } => {
                self.flush_residual(user_id, out);
                if let Some(mut buf) = self.speakers.remove(&user_id)
                    && let Some(dumper) = buf.dumper.as_mut()
                {
                    dumper.finalize(self.config.target_sample_rate);
                }
                let disconnected_ssrcs: Vec<u32> = self
                    .ssrc_map
                    .iter()
                    .filter_map(|e| (*e.value() == user_id).then_some(*e.key()))
                    .collect();
                for ssrc in disconnected_ssrcs {
                    self.ssrc_map.remove(&ssrc);
                    self.decoders.remove(&ssrc);
                    self.unresolved.remove(&ssrc);
                }
                out.push(AudioEvent::ClientDisconnect { user_id });
            }
        }
    }

    pub fn process_silence_tick(&mut self, now: Instant, out: &mut Vec<AudioEvent>) {
        let silent_active_users: Vec<UserId> = self
            .speakers
            .iter()
            .filter_map(|(&uid, state)| {
                (state.is_speaking
                    && now.saturating_duration_since(state.last_packet_at) >= PACKET_SILENCE_GAP)
                    .then_some(uid)
            })
            .collect();

        for user_id in silent_active_users {
            self.ingest_silence_tick(user_id, out);
        }

        self.unresolved.retain(|_, buf| {
            buf.age_ticks += 1;
            buf.age_ticks <= MAX_UNRESOLVED_TICKS
        });
    }

    fn get_or_create_speaker(&mut self, user_id: UserId) -> &mut SpeakerBuffer {
        let frame_samples = self.config.frame_samples();
        let debug_dump = self.config.debug_dump_pcm;
        let sample_rate = self.config.target_sample_rate;
        let guild_id = self.guild_id;
        let logger = Arc::clone(&self.logger);

        self.speakers.entry(user_id).or_insert_with(|| {
            let dumper = if debug_dump {
                match WavDumper::create(guild_id, user_id, sample_rate) {
                    Ok(d) => Some(d),
                    Err(err) => {
                        logger.error(
                            "wav_dumper",
                            format!("failed to create debug wav for user {user_id}: {err}"),
                        );
                        None
                    }
                }
            } else {
                None
            };
            SpeakerBuffer::new(frame_samples, dumper)
        })
    }

    pub fn ingest_speaker_tick(
        &mut self,
        user_id: UserId,
        samples: &[i16],
        out: &mut Vec<AudioEvent>,
    ) {
        let rms = compute_rms(samples);
        let is_speech = rms >= self.config.rms_gate_threshold;
        let trailing = self.config.trailing_silence_frames;
        let frame_samples = self.config.frame_samples();

        let speaker = self.get_or_create_speaker(user_id);
        speaker.last_packet_at = Instant::now();

        if is_speech {
            if !speaker.is_speaking {
                while let Some(pre) = speaker.pre_roll.pop_front() {
                    speaker.pcm.extend_from_slice(&pre);
                }
                speaker.is_speaking = true;
            }
            speaker.frame_has_speech = true;
            speaker.trailing_silence_remaining = trailing;
            speaker.pcm.extend_from_slice(samples);
            Self::drain_complete_frames(user_id, speaker, frame_samples, out);
        } else if speaker.is_speaking {
            speaker.pcm.extend_from_slice(samples);
            Self::drain_complete_frames(user_id, speaker, frame_samples, out);
        } else {
            speaker.push_pre_roll(samples);
        }
    }

    fn ingest_silence_tick(&mut self, user_id: UserId, out: &mut Vec<AudioEvent>) {
        let frame_samples = self.config.frame_samples();
        let tick_samples = self.config.tick_samples();
        let Some(speaker) = self.speakers.get_mut(&user_id) else {
            return;
        };
        if !speaker.is_speaking {
            return;
        }

        speaker.pcm.resize(speaker.pcm.len() + tick_samples, 0);
        Self::drain_complete_frames(user_id, speaker, frame_samples, out);
    }

    fn drain_complete_frames(
        user_id: UserId,
        speaker: &mut SpeakerBuffer,
        frame_samples: usize,
        out: &mut Vec<AudioEvent>,
    ) {
        while speaker.pcm.len() >= frame_samples {
            let chunk: Vec<i16> = speaker.pcm.drain(..frame_samples).collect();
            let pcm_le = samples_to_le_bytes(&chunk);
            if let Some(dumper) = speaker.dumper.as_mut() {
                dumper.write_pcm(&pcm_le);
            }

            let is_speech = speaker.frame_has_speech;
            speaker.frame_has_speech = false;

            out.push(AudioEvent::Frame {
                user_id,
                pcm_le,
                is_speech,
            });

            if !is_speech {
                if speaker.trailing_silence_remaining > 0 {
                    speaker.trailing_silence_remaining -= 1;
                }
                if speaker.trailing_silence_remaining == 0 {
                    speaker.is_speaking = false;
                    speaker.pcm.clear();
                    speaker.pre_roll.clear();
                    out.push(AudioEvent::SpeechStopped { user_id });
                    break;
                }
            }
        }
    }

    fn flush_residual(&mut self, user_id: UserId, out: &mut Vec<AudioEvent>) {
        let frame_samples = self.config.frame_samples();
        let Some(speaker) = self.speakers.get_mut(&user_id) else {
            return;
        };
        if !speaker.pcm.is_empty() {
            if speaker.pcm.len() < frame_samples {
                speaker.pcm.resize(frame_samples, 0);
            }
            let chunk = std::mem::take(&mut speaker.pcm);
            let pcm_le = samples_to_le_bytes(&chunk);
            if let Some(dumper) = speaker.dumper.as_mut() {
                dumper.write_pcm(&pcm_le);
            }
            let is_speech = speaker.frame_has_speech;
            speaker.frame_has_speech = false;
            out.push(AudioEvent::Frame {
                user_id,
                pcm_le,
                is_speech,
            });
        }
        speaker.is_speaking = false;
        speaker.pre_roll.clear();
        speaker.trailing_silence_remaining = 0;
    }

    fn finalize_dumpers(&mut self) {
        let sample_rate = self.config.target_sample_rate;
        for speaker in self.speakers.values_mut() {
            if let Some(dumper) = speaker.dumper.as_mut() {
                dumper.finalize(sample_rate);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_quiet_samples_during_speech_and_emits_speech_stopped() {
        let cfg = AudioConfig {
            target_sample_rate: 16000,
            frame_duration_ms: 100,
            rms_gate_threshold: 150.0,
            trailing_silence_frames: 2,
            debug_dump_pcm: false,
        };
        let mut agg = FrameAggregator::new(
            GuildId::new(1),
            cfg,
            Arc::new(DashMap::new()),
            SessionLogger::noop(),
        );
        let uid = UserId::new(42);
        let mut out = Vec::new();

        let quiet_tick = vec![80i16; 320];
        agg.ingest_speaker_tick(uid, &quiet_tick, &mut out);
        assert!(out.is_empty());

        let loud_tick = vec![500i16; 320];
        agg.ingest_speaker_tick(uid, &loud_tick, &mut out);
        agg.ingest_speaker_tick(uid, &quiet_tick, &mut out);
        agg.ingest_speaker_tick(uid, &loud_tick, &mut out);
        agg.ingest_speaker_tick(uid, &loud_tick, &mut out);

        assert_eq!(out.len(), 1);
        match &out[0] {
            AudioEvent::Frame {
                user_id,
                pcm_le,
                is_speech,
            } => {
                assert_eq!(*user_id, uid);
                assert!(*is_speech);
                assert_eq!(pcm_le.len(), 1600 * 2);
                let s0 = i16::from_le_bytes([pcm_le[0], pcm_le[1]]);
                let s640 = i16::from_le_bytes([pcm_le[640 * 2], pcm_le[640 * 2 + 1]]);
                assert_eq!(s0, 80);
                assert_eq!(s640, 80);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        out.clear();
        for _ in 0..10 {
            agg.ingest_speaker_tick(uid, &quiet_tick, &mut out);
        }
        assert!(
            matches!(out.last(), Some(AudioEvent::SpeechStopped { user_id }) if *user_id == uid)
        );
    }

    #[test]
    fn decodes_rtp_opus_packets_and_recovers_unresolved_ssrc() {
        let cfg = AudioConfig {
            target_sample_rate: 16000,
            frame_duration_ms: 100,
            rms_gate_threshold: 150.0,
            trailing_silence_frames: 2,
            debug_dump_pcm: false,
        };
        let mut agg = FrameAggregator::new(
            GuildId::new(1),
            cfg,
            Arc::new(DashMap::new()),
            SessionLogger::noop(),
        );
        let mut encoder =
            opus2::Encoder::new(16000, OpusChannels::Mono, opus2::Application::Voip).unwrap();
        let ssrc = 12345u32;
        let uid = UserId::new(99);
        let mut out = Vec::new();

        let mut opus_packets = Vec::new();
        for tick in 0..6u16 {
            let pcm: Vec<i16> = (0..320)
                .map(|i| {
                    let t = (tick as usize * 320 + i) as f32 / 16000.0;
                    (f32::sin(2.0 * std::f32::consts::PI * 440.0 * t) * 4000.0) as i16
                })
                .collect();
            let mut buf = vec![0u8; 512];
            let len = encoder.encode(&pcm, &mut buf).unwrap();
            buf.truncate(len);
            opus_packets.push((tick + 1, buf));
        }

        for (seq, opus_data) in opus_packets.iter().take(3) {
            agg.process_event(
                RawTickEvent::RtpPacket {
                    ssrc,
                    seq: *seq,
                    opus_data: opus_data.clone(),
                },
                &mut out,
            );
        }
        assert!(out.is_empty());

        agg.process_event(
            RawTickEvent::SpeakingStateUpdate { ssrc, user_id: uid },
            &mut out,
        );
        for (seq, opus_data) in opus_packets.iter().skip(3) {
            agg.process_event(
                RawTickEvent::RtpPacket {
                    ssrc,
                    seq: *seq,
                    opus_data: opus_data.clone(),
                },
                &mut out,
            );
        }

        assert!(
            out.iter()
                .any(|e| matches!(e, AudioEvent::Frame { user_id, is_speech: true, .. } if *user_id == uid)),
            "expected decoded speech frame for resolved speaker"
        );
    }
}
