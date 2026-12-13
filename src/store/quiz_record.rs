use serenity::model::id::UserId;

#[derive(Debug, Clone, PartialEq)]
pub struct QuizRecord {
    pub user_id: UserId,
    pub quiz_id: i64,
    pub is_correct: bool,
    pub difficulty: Option<f32>,
    pub answered_at: i64,
}
