use std::sync::LazyLock;

use anyhow::Context;
use scraper::{ElementRef, Html, Selector};

pub(super) struct ParenSpan<'a> {
    pub start: usize,
    pub end: usize,
    pub inner: &'a str,
}

static ROW_SELECTOR: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("#detail-table > tbody > tr, #detail-table > tr").unwrap());
static LIST_ROW_SELECTOR: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("#q-list-table > tbody > tr[data-qid], #q-list-table > tr[data-qid]").unwrap()
});
static TH_SELECTOR: LazyLock<Selector> = LazyLock::new(|| Selector::parse("th").unwrap());
static TD_SELECTOR: LazyLock<Selector> = LazyLock::new(|| Selector::parse("td").unwrap());
static DIV_SELECTOR: LazyLock<Selector> = LazyLock::new(|| Selector::parse("div").unwrap());
static TAG_SELECTOR: LazyLock<Selector> = LazyLock::new(|| Selector::parse("span.badge").unwrap());

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuizRating {
    pub likes: u32,
    pub bookmarks: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Quiz {
    pub question: String,
    pub answer: String,
    pub tags: Vec<String>,
    pub rating: QuizRating,
    pub difficulty: Option<f32>,
}

impl Quiz {
    pub fn parse(html: &str) -> anyhow::Result<Self> {
        let document = Html::parse_document(html);
        let mut rows = document.select(&ROW_SELECTOR);

        let mut question = None;
        let mut answer = None;
        let mut tags = Vec::new();
        let mut likes = 0;
        let mut bookmarks = 0;
        let mut difficulty = None;

        while let Some(row) = rows.next() {
            let Some(th) = row.select(&TH_SELECTOR).next() else {
                continue;
            };
            let Some(value_row) = rows.next() else {
                break;
            };
            let Some(td) = value_row.select(&TD_SELECTOR).next() else {
                continue;
            };

            let header = collect_trimmed_text(th);
            match header.as_str() {
                "問題" => {
                    let text = collect_trimmed_text(td);
                    if !text.is_empty() {
                        question = Some(text);
                    }
                }
                "答え" => {
                    let text = td
                        .select(&DIV_SELECTOR)
                        .next()
                        .map(collect_trimmed_text)
                        .unwrap_or_else(|| collect_trimmed_text(td));
                    if !text.is_empty() {
                        answer = Some(text);
                    }
                }
                "タグ" => {
                    tags = td
                        .select(&TAG_SELECTOR)
                        .map(collect_trimmed_text)
                        .filter(|t| !t.is_empty())
                        .collect();
                }
                "統計情報" => {
                    for div in td.select(&DIV_SELECTOR) {
                        let text = collect_trimmed_text(div);
                        if text.starts_with("平均難易度:") {
                            difficulty = parse_difficulty(&text);
                        } else if let Some(rest) = text.strip_prefix("総いいね数:") {
                            likes = rest
                                .trim()
                                .parse::<u32>()
                                .context("総いいね数のパースに失敗しました")?;
                        } else if let Some(rest) = text.strip_prefix("総ブクマ数:") {
                            bookmarks = rest
                                .trim()
                                .parse::<u32>()
                                .context("総ブクマ数のパースに失敗しました")?;
                        }
                    }
                }
                _ => {}
            }
        }

        let question = question.context("問題が見つかりませんでした")?;
        let answer = answer.context("答えが見つかりませんでした")?;

        Ok(Self {
            question,
            answer,
            tags,
            rating: QuizRating { likes, bookmarks },
            difficulty,
        })
    }
}

fn collect_trimmed_text(element: ElementRef<'_>) -> String {
    let s: String = element.text().collect();
    s.trim().to_string()
}

fn parse_difficulty(text: &str) -> Option<f32> {
    let start = text.rfind('(')? + 1;
    let end = text[start..].find(')')? + start;
    text.get(start..end)
        .and_then(|s| s.trim().parse::<f32>().ok())
}

pub fn parse_quiz_ids(html: &str) -> anyhow::Result<Vec<i64>> {
    let document = Html::parse_document(html);
    let qids: Vec<_> = document
        .select(&LIST_ROW_SELECTOR)
        .filter_map(|row| row.value().attr("data-qid"))
        .filter_map(|qid| qid.trim().parse::<i64>().ok())
        .collect();

    anyhow::ensure!(!qids.is_empty(), "");

    Ok(qids)
}
