use serde_json::Value;
use std::{
    collections::HashMap,
    io::Read,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, Thread},
    time::Duration,
};

const POLL: Duration = Duration::from_secs(300);
const TIMEOUT: Duration = Duration::from_secs(6);
const MAX_BYTES: u64 = 512 * 1024;
type Colors = HashMap<String, u32>;

fn parse(bytes: &[u8]) -> Option<Colors> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    if value["schema"] != 1 {
        return None;
    }
    let players = value["players"].as_object()?;
    Some(
        players
            .iter()
            .filter(|(name, _)| {
                (1..=16).contains(&name.len())
                    && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
            .filter_map(|(name, color)| {
                let color = u32::try_from(color.as_u64()?).ok()?;
                (1..=0xffffff)
                    .contains(&color)
                    .then(|| (name.to_ascii_lowercase(), color))
            })
            .collect(),
    )
}

fn fetch(agent: &ureq::Agent, url: &str, tag: &mut String) -> Option<Colors> {
    let response = agent.get(url).set("If-None-Match", tag).call().ok()?;
    if response.status() != 200 {
        return None;
    }
    let next = response.header("ETag").unwrap_or_default().to_owned();
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let colors = parse(&bytes)?;
    *tag = next;
    Some(colors)
}

pub struct RoleColors {
    colors: Arc<Mutex<Colors>>,
    stop: Arc<AtomicBool>,
    worker: Option<Thread>,
}
impl RoleColors {
    pub fn start(url: String) -> Self {
        let colors = Arc::new(Mutex::new(Colors::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, stopped) = (colors.clone(), stop.clone());
        let worker = thread::Builder::new()
            .name("draim-role-colors".into())
            .spawn(move || {
                let agent = ureq::AgentBuilder::new()
                    .timeout(TIMEOUT)
                    .redirects(0)
                    .user_agent("DraimHorizons roles")
                    .build();
                let mut tag = String::new();
                while !stopped.load(Ordering::Acquire) {
                    if let Some(next) = fetch(&agent, &url, &mut tag) {
                        *shared.lock().unwrap_or_else(|e| e.into_inner()) = next;
                    }
                    if !stopped.load(Ordering::Acquire) {
                        thread::park_timeout(POLL);
                    }
                }
            })
            .ok()
            .map(|handle| handle.thread().clone());
        Self {
            colors,
            stop,
            worker,
        }
    }
    pub fn get(&self, name: &str) -> Option<u32> {
        self.colors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&name.to_ascii_lowercase())
            .copied()
    }
}
impl Drop for RoleColors {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = &self.worker {
            worker.unpark();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpListener, time::Instant};
    #[test]
    fn only_valid_names_and_colours_are_kept() {
        let body = br#"{"schema":1,"players":{"Alex":16711680,"bad name":1,"zero":0,"big":16777216,"text":"x","seventeen_letters":5}}"#;
        assert_eq!(
            parse(body),
            Some(HashMap::from([("alex".into(), 0xff0000)]))
        );
        assert_eq!(parse(br#"{"schema":2,"players":{}}"#), None);
        assert_eq!(parse(b"<html>"), None);
    }
    #[test]
    fn a_failed_or_unchanged_answer_keeps_the_last_colours() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1/players", server.local_addr().unwrap());
        let answers = thread::spawn(move || {
            let body = r#"{"schema":1,"players":{"alex":255}}"#;
            let ok = format!(
                "HTTP/1.1 200 OK\r\nETag: \"a\"\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let mut seen = Vec::new();
            for answer in [
                ok.as_str(),
                "HTTP/1.1 304 Not Modified\r\nConnection: close\r\n\r\n",
                "HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
            ] {
                let (mut stream, _) = server.accept().unwrap();
                let mut buffer = [0; 2048];
                let n = stream.read(&mut buffer).unwrap();
                seen.push(String::from_utf8_lossy(&buffer[..n]).into_owned());
                stream.write_all(answer.as_bytes()).unwrap();
            }
            seen
        });
        let agent = ureq::AgentBuilder::new().timeout(TIMEOUT).build();
        let mut tag = String::new();
        assert_eq!(fetch(&agent, &url, &mut tag).unwrap()["alex"], 255);
        assert_eq!(fetch(&agent, &url, &mut tag), None);
        assert_eq!(fetch(&agent, &url, &mut tag), None);
        assert_eq!(tag, "\"a\"");
        assert!(answers.join().unwrap()[1].contains("If-None-Match: \"a\""));
    }
    #[test]
    fn dropping_the_poller_stops_its_thread() {
        let poller = RoleColors::start("http://127.0.0.1:1/".into());
        let colors = Arc::downgrade(&poller.colors);
        assert_eq!(poller.get("Alex"), None);
        drop(poller);
        let end = Instant::now() + Duration::from_secs(10);
        while colors.upgrade().is_some() && Instant::now() < end {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(colors.upgrade().is_none());
    }
}
