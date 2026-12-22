#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct QuizData {
    pub correct_count: u32,
    pub incorrect_count: u32,
    pub avg_correct_difficulty: Option<f64>,
    pub last_answered_at: Option<i64>,
}

impl QuizData {
    pub fn total_count(&self) -> u32 {
        self.correct_count.saturating_add(self.incorrect_count)
    }

    pub fn accuracy(&self) -> Option<f64> {
        let total = self.total_count();
        if total == 0 {
            return None;
        }
        Some((self.correct_count as f64 / total as f64) * 100.0)
    }

    #[must_use]
    pub fn score(&self) -> u64 {
        let correct_rate = self.accuracy().unwrap_or(1.0) as u64;
        let avg_diff = self
            .avg_correct_difficulty
            .map(|x| x * self.correct_count as f64)
            .unwrap_or(1.0) as u64;

        correct_rate * avg_diff
    }

    pub const fn clean(&mut self) {
        self.correct_count = 0;
        self.incorrect_count = 0;
        self.avg_correct_difficulty = None;
        self.last_answered_at = None;
    }
}
