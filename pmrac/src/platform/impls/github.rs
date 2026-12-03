use crate::platform::{
    github::{App, Error},
    Platform,
};

impl Platform {
    pub fn github_app(&self) -> Result<App, Error> {
        self.0.github_conf.to_app()
    }
}
