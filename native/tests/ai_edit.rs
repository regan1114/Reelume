use reelume_native::{
    ai_edit::{self, Plan, Segment},
    editing,
    project::{Extra, Project},
    storage::MediaRecord,
};
use uuid::Uuid;
#[test]
fn invalid_plans_never_change_timeline_and_valid_plans_keep_speed_and_source() {
    let mut p = Project::default();
    let mut c = editing::new_clip("video", "main", 30, 120, "source");
    c.source_in = 2.0;
    c.speed = 2.0;
    c.media_id = Some(Uuid::new_v4());
    p.clips.push(c.clone());
    let m = MediaRecord {
        id: c.media_id.unwrap(),
        name: "video".into(),
        path: "unused.mp4".into(),
        kind: "video".into(),
        duration: 10.0,
        width: 1280,
        height: 720,
        size: 1,
        has_audio: true,
        owned: false,
        extra: Extra::new(),
    };
    let valid = Plan {
        segments: vec![
            Segment {
                start: 3.0,
                end: 5.0,
                reason: "A".into(),
            },
            Segment {
                start: 8.0,
                end: 10.0,
                reason: "B".into(),
            },
        ],
    };
    assert!(ai_edit::parse_plan("{\"segments\":[{\"start\":1,\"end\":4}]}", 2.0, 10.0).is_err());
    let plan = ai_edit::parse_plan(
        &format!("```json\n{}\n```", serde_json::to_string(&valid).unwrap()),
        2.0,
        10.0,
    )
    .unwrap();
    ai_edit::apply(&mut p, &c, &m, &plan).unwrap();
    assert_eq!(p.clips.len(), 2);
    assert_eq!(
        (p.clips[0].start, p.clips[0].duration, p.clips[0].source_in),
        (30, 30, 3.0)
    );
    assert_eq!(
        (p.clips[1].start, p.clips[1].duration, p.clips[1].source_in),
        (60, 30, 8.0)
    );
    let before = serde_json::to_value(&p).unwrap();
    assert!(ai_edit::apply(&mut p, &c, &m, &plan).is_err());
    assert_eq!(before, serde_json::to_value(&p).unwrap());
}
#[test]
fn api_config_serialization_never_saves_the_key() {
    let mut config = ai_edit::Config::default();
    config.api_key = "secret-example".into();
    assert!(
        !serde_json::to_string(&config)
            .unwrap()
            .contains("secret-example")
    );
}
#[test]
#[ignore = "requires permission to bind a local test socket"]
fn api_worker_reads_local_chat_completions_response() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        process::{Command, Stdio},
    };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap();
    let thread = std::thread::spawn(move || {
        let (mut socket, _) = server.accept().unwrap();
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let mut request = vec![];
        let mut buf = [0; 4096];
        loop {
            let n = socket.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            request.extend_from_slice(&buf[..n]);
            if request.windows(4).any(|x| x == b"\r\n\r\n") {
                break;
            }
        }
        let body=serde_json::json!({"choices":[{"message":{"content":"{\"segments\":[{\"start\":0,\"end\":1}]}"}}]}).to_string();
        write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_reelume-native"))
        .arg("--ai-api-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let request = serde_json::json!({"endpoint":format!("http://{addr}/chat/completions"),"body":{"model":"test","messages":[]}});
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    thread.join().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(ai_edit::parse_plan(&String::from_utf8(output.stdout).unwrap(), 0.0, 1.0).is_ok());
}
