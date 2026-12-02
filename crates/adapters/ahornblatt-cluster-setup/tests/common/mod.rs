#![allow(dead_code)]

use ahornblatt_cluster_setup::testing::{DOMAIN, FakeEnv, fake_env};
use ahornblatt_cluster_setup::{Services, Settings};

pub struct Env {
    pub env: FakeEnv,
    pub services: Services,
}

/// SPIRE installed, OpenBao with an admin token and the JWT auth method enabled.
pub fn env() -> Env {
    let env = fake_env(DOMAIN);
    env.bao
        .lock()
        .unwrap()
        .auth
        .insert("jwt".into(), "jwt".into());
    let services = Services::new(
        Settings::default(),
        env.fake.cluster(),
        Some("root-token".into()),
    );
    Env { env, services }
}

pub fn without_token(env: &Env) -> Services {
    Services::new(Settings::default(), env.env.fake.cluster(), None)
}
