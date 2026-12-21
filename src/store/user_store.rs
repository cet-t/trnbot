use hashbrown::{HashMap, hash_map::Keys};
use serenity::model::id::UserId;

use crate::store::user_data::UserData;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct UserStore {
    users: HashMap<UserId, UserData>,
}

#[allow(dead_code)]
impl UserStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ids(&self) -> Keys<'_, UserId, UserData> {
        self.users.keys()
    }

    pub fn users(&self) -> &HashMap<UserId, UserData> {
        &self.users
    }

    pub fn user(&self, id: impl AsRef<UserId>) -> Option<&UserData> {
        self.users.get(id.as_ref())
    }

    pub fn user_mut(&mut self, id: UserId) -> Option<&mut UserData> {
        self.users.get_mut(&id)
    }

    pub fn add(&mut self, id: UserId, data: UserData) {
        self.users.insert(id, data);
    }

    pub fn clean(&mut self, id: UserId) {
        if let Some(user) = self.users.get_mut(&id) {
            user.clean();
        }
    }

    pub fn remove(&mut self, id: UserId) -> Option<UserData> {
        self.users.remove(&id)
    }
}
