use claim_borders_relay_client::{
    task_client::{Command, TaskClient},
    tasks::{ClaimState, Message, MyState, View},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

fn wait(client: &TaskClient, what: &str, ready: impl Fn(&View) -> bool) -> Arc<View> {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        let view = client.view();
        if ready(&view) {
            println!("ok: {what}");
            return view;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out: {what}: {:?}", client.view().message);
}
fn refresh(client: &TaskClient, what: &str, ready: impl Fn(&View) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        client.send(Command::Refresh);
        std::thread::sleep(Duration::from_millis(100));
        if ready(&client.view()) {
            println!("ok: {what}");
            return;
        }
    }
    panic!("timed out: {what}: {:?}", client.view().message);
}
fn main() {
    let url = std::env::var("DH_TASKS_E2E_URL").expect("local mock task API URL");
    let code = std::env::var("DH_TASKS_E2E_CODE").expect("pairing code");
    let root = std::env::temp_dir().join(format!("draim-tasks-smoke-{}", std::process::id()));
    let path = root.join("tasks.json");
    let client = TaskClient::start(url.clone(), path.clone());
    client.send(Command::Link("WRONG".into()));
    wait(
        &client,
        "a wrong code is refused",
        |v| matches!(&v.message, Some(Message::Refused(code, _)) if code == "invalid_code"),
    );
    client.send(Command::Link(code));
    let view = wait(&client, "linked and loaded", |v| v.linked && v.loaded);
    assert_eq!(view.tasks.len(), 4);
    assert!(client.take_news().is_empty());
    client.send(Command::Accept("42".into()));
    wait(&client, "accepted", |v| {
        v.message == Some(Message::Accepted) && v.task("42").unwrap().my_state == MyState::Accepted
    });
    client.send(Command::Release("42".into()));
    wait(&client, "released", |v| {
        v.message == Some(Message::Released)
    });
    client.send(Command::Release("44".into()));
    wait(
        &client,
        "a mandatory task stays",
        |v| matches!(&v.message, Some(Message::Refused(code, _)) if code == "release_blocked"),
    );
    client.send(Command::Accept("42".into()));
    wait(&client, "accepted again", |v| {
        v.message == Some(Message::Accepted)
    });
    client.send(Command::Pin(Some("42".into())));
    client.send(Command::Submit {
        task: "42".into(),
        amount: 1728,
        worked_seconds: None,
        note: "One full box".into(),
    });
    let view = wait(&client, "submitted, still unapproved", |v| v.submitted == 1);
    let progress = view.task("42").unwrap().progress;
    assert_eq!((progress.approved, progress.my_pending), (0, 1728));
    assert_eq!(view.salary.unwrap().current.total, 500);
    drop(client);
    let client = TaskClient::start(url, path.clone());
    wait(&client, "the link and the pin survive a restart", |v| {
        v.linked && !v.stale && v.pinned.as_deref() == Some("42")
    });
    refresh(&client, "the review arrives with the salary", |v| {
        v.claims.iter().any(|c| c.state == ClaimState::Approved)
            && v.task("42").unwrap().progress.mine == 1728
            && v.salary.unwrap().current.total == 510
    });
    let end = Instant::now() + Duration::from_secs(20);
    let mut news = Vec::new();
    while news.is_empty() && Instant::now() < end {
        client.send(Command::Refresh);
        std::thread::sleep(Duration::from_millis(100));
        news = client.take_news();
    }
    assert!(!news.is_empty(), "a new task is announced");
    println!("ok: a new task is announced");
    client.send(Command::Unlink);
    wait(&client, "unlinked", |v| {
        !v.linked && v.message == Some(Message::Unlinked)
    });
    assert!(!path.exists());
    let _ = std::fs::remove_dir_all(root);
    println!("PASS");
}
