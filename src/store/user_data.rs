use crate::store::quiz_data::QuizData;

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UserData {
    pub quiz: QuizData,
}

impl UserData {
    pub fn clean(&mut self) {
        self.quiz.clean();
    }
}
