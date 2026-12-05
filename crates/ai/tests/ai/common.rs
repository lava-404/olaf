#![allow(dead_code)]
use futures_util::future::BoxFuture;
use jobpilot_ai::backend::{CompletionRequest, InferenceBackend};
use jobpilot_core::profile::*;
use jobpilot_core::{Error, Result};
use std::sync::Mutex;

/// Scripted backend: returns queued responses and records every prompt it receives.
pub struct Scripted {
    pub replies: Mutex<Vec<Result<String>>>,
    pub seen: Mutex<Vec<CompletionRequest>>,
}
impl Scripted {
    pub fn new(replies: Vec<Result<String>>) -> Self { Self { replies: Mutex::new(replies.into_iter().rev().collect()), seen: Default::default() } }
    pub fn ok(s: &str) -> Result<String> { Ok(s.to_string()) }
    pub fn prompts(&self) -> Vec<CompletionRequest> { self.seen.lock().unwrap().clone() }
}
impl InferenceBackend for Scripted {
    fn complete(&self, req: CompletionRequest) -> BoxFuture<'_, Result<String>> {
        self.seen.lock().unwrap().push(req);
        let r = self.replies.lock().unwrap().pop().unwrap_or_else(|| Err(Error::Ai("script exhausted".into())));
        Box::pin(async move { r })
    }
    fn model_label(&self) -> String { "scripted".into() }
}

pub fn profile() -> Profile {
    let mut p = Profile::default();
    p.contact = Contact { full_name: Some("Lavanya Test".into()), email: Some("lav@example.test".into()), phone: None, location: Some("Mumbai".into()) };
    p.summary = Some("Fullstack developer focused on Solana and web.".into());
    p.skills = ["Rust", "TypeScript", "Solana", "PostgreSQL", "React"].iter().map(|n| Skill { id: String::new(), name: n.to_string(), category: None }).collect();
    p.experience = vec![Experience { id: String::new(), company: "Acme Labs".into(), title: "Software Engineering Intern".into(), location: None, start: Some("Jun 2025".into()), end: Some("Aug 2025".into()),
        bullets: vec![
            Bullet { id: String::new(), text: "Built a Rust service that processed 5000 events per second using PostgreSQL.".into() },
            Bullet { id: String::new(), text: "Wrote React dashboards for internal analytics.".into() },
        ] }];
    p.projects = vec![
        Project { id: String::new(), name: "YieldVault".into(), url: None, technologies: vec!["Solana".into(), "Rust".into()], bullets: vec![Bullet { id: String::new(), text: "Designed a principal-protected yield program on Solana.".into() }] },
        Project { id: String::new(), name: "FocusTube".into(), url: None, technologies: vec!["TypeScript".into()], bullets: vec![Bullet { id: String::new(), text: "Built a Chrome extension in TypeScript that blocks Shorts.".into() }] },
    ];
    p.education = vec![Education { id: String::new(), institution: "VESIT".into(), degree: Some("B.Tech".into()), field: Some("Computer Engineering".into()), start: Some("2024".into()), end: Some("2028".into()), details: vec![] }];
    p.achievements = vec![Achievement { id: String::new(), text: "Finalist at a Solana hackathon.".into() }];
    p.ensure_ids();
    p
}

pub const JOB: &str = "We are hiring a Backend Engineer. You will build Rust services with PostgreSQL and Kubernetes. 1+ years experience.";
