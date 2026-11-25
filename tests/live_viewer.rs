use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::{Child, Command, Stdio},
    time::Duration,
};

struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn request(host: &str, method: &str, path: &str, body: &str) -> String {
    let mut socket = TcpStream::connect(host).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(socket,"{method} {path} HTTP/1.0\r\nHost: {host}\r\nOrigin: http://{host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
    let mut response = String::new();
    socket.read_to_string(&mut response).unwrap();
    response
}
fn json_body(response: String) -> Value {
    serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap()
}

fn live_scene(host: &str) -> Value {
    let html = request(host, "GET", "/", "");
    let document = html
        .split_once("const data=")
        .unwrap()
        .1
        .split_once(";</script>")
        .unwrap()
        .0;
    serde_json::from_str(document).unwrap()
}
#[test]
fn view_opens_the_main_assembly_and_exposes_a_local_url_for_automation() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("fixture.json");
    fs::write(&project, include_bytes!("../examples/fixture.json")).unwrap();
    let mut process = Running(
        Command::new(env!("CARGO_BIN_EXE_cadex"))
            .arg("view")
            .arg(project)
            .arg("--no-open")
            .args(["--section", "Z=2.5", "--keep-higher"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut line = String::new();
    BufReader::new(process.0.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let reply: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(reply["result"]["object"], "inspection_fixture");
    assert_eq!(
        reply["result"]["viewer_url"],
        format!(
            "{}/#section=z,2.5,higher",
            reply["result"]["url"].as_str().unwrap()
        )
    );
    let host = reply["result"]["url"]
        .as_str()
        .unwrap()
        .strip_prefix("http://")
        .unwrap();
    assert!(request(host, "GET", "/", "").contains("upper/disc"));
}
#[test]
fn selection_expires_on_rebuild_and_last_good_view_survives_an_invalid_edit() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("p.json");
    let original = include_bytes!("../examples/plate.json");
    fs::write(&path, original).unwrap();
    let mut child = Running(
        Command::new(env!("CARGO_BIN_EXE_cadex"))
            .arg("watch")
            .arg(&path)
            .args(["plate", "--port", "0"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut line = String::new();
    BufReader::new(child.0.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let start: Value = serde_json::from_str(&line).unwrap();
    let host = start["result"]["url"]
        .as_str()
        .unwrap()
        .strip_prefix("http://")
        .unwrap();
    let rev = &start["result"]["revision"];
    let scene = live_scene(host);
    assert_eq!(scene["revision"], *rev);
    assert!(
        scene["dimensions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["kind"] == "diameter"
                && d["value"].as_f64().is_some_and(|v| (v - 6.6).abs() < 1e-8))
    );
    assert_eq!(scene["occurrences"][0]["path"], "plate");
    let selection = json!({"part":"plate","occurrence":"plate","face_index":0,"point_mm":[0,20,3]});
    let body = json!({"revision":rev,"selection":selection}).to_string();
    assert!(request(host, "POST", "/selection", &body).starts_with("HTTP/1.0 200"));
    assert_eq!(
        json_body(request(host, "GET", "/selection", ""))["selection"],
        selection
    );
    let match_output = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .arg("surface")
        .arg(&path)
        .args(["plate", "0", "20", "3", "--occurrence", "plate"])
        .output()
        .unwrap();
    assert!(match_output.status.success());
    let matches: Value = serde_json::from_slice(&match_output.stdout).unwrap();
    assert_eq!(
        matches["result"]["matches"][0]["face_index"],
        selection["face_index"]
    );
    for (key, bad) in [
        ("part", json!("wrong")),
        ("occurrence", json!("missing")),
        ("face_index", json!(1000000)),
        ("point_mm", json!([1000, 0, 0])),
    ] {
        let mut picked = selection.clone();
        picked[key] = bad;
        let body = json!({"revision":rev,"selection":picked}).to_string();
        assert!(request(host, "POST", "/selection", &body).starts_with("HTTP/1.0 400"));
    }
    assert_eq!(
        json_body(request(host, "GET", "/selection", ""))["selection"],
        selection
    );
    fs::write(&path, b"{").unwrap();
    let status = json_body(request(host, "GET", "/status", ""));
    assert!(status["error"].is_string());
    assert_eq!(&status["revision"], rev);
    let invalid_pick = json_body(request(host, "GET", "/selection", ""));
    assert!(invalid_pick["error"].is_string() && invalid_pick["selection"].is_null());
    assert!(request(host, "POST", "/selection", &body).contains("unresolved rebuild error"));
    let mut fixed: Value = serde_json::from_slice(original).unwrap();
    fixed["parts"][0]["parameters"]["width"] = json!(140);
    fs::write(&path, fixed.to_string()).unwrap();
    let status = json_body(request(host, "GET", "/status", ""));
    assert!(status["error"].is_null());
    assert_ne!(&status["revision"], rev);
    assert!(json_body(request(host, "GET", "/selection", ""))["selection"].is_null());
    assert!(request(host, "POST", "/selection", &body).contains("Stale model selection"));
    // A revision restored by a sync client can have identical size and
    // timestamps. Real content still determines the displayed revision.
    let stamp = fs::metadata(&path).unwrap().modified().unwrap();
    let length = fs::metadata(&path).unwrap().len();
    fixed["parts"][0]["parameters"]["width"] = json!(150);
    fs::write(&path, fixed.to_string()).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    assert_eq!(fs::metadata(&path).unwrap().len(), length);
    let restored = json_body(request(host, "GET", "/status", ""));
    assert_ne!(restored["revision"], status["revision"]);
    assert!(restored["error"].is_null());
    fs::write(
        &path,
        br#"{"format":"cadex/1","units":"mm","parameters":{"a":1,"a":2}}"#,
    )
    .unwrap();
    let invalid = json_body(request(host, "GET", "/status", ""));
    assert!(
        invalid["error"]
            .as_str()
            .unwrap()
            .contains("Duplicate JSON key")
    );
    assert_eq!(invalid["revision"], restored["revision"]);
}

#[test]
fn watch_opens_a_partial_drawing_revision_and_recovers_its_dimensions() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("unfinished.json");
    let mut project: Value =
        serde_json::from_slice(include_bytes!("../examples/plate.json")).unwrap();
    project["drawings"].as_array_mut().unwrap().push(json!({
        "id":"edge_measure","title":"Overall width","ref":"plate",
        "dimensions":[{"view":"top","axis":"z","from":[0,0],"to":[100,0],"at":-4}]
    }));
    fs::write(&file, serde_json::to_vec(&project).unwrap()).unwrap();
    let mut child = Running(
        Command::new(env!("CARGO_BIN_EXE_cadex"))
            .arg("watch")
            .arg(&file)
            .args(["plate", "--port", "0"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut line = String::new();
    BufReader::new(child.0.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let start: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(start["ok"], true, "{line}");
    let host = start["result"]["url"]
        .as_str()
        .unwrap()
        .strip_prefix("http://")
        .unwrap();
    let initial = live_scene(host);
    assert_eq!(initial["dimensionWarnings"][0]["drawing"], "edge_measure");
    assert!(
        initial["dimensions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["drawing"] == "plate_detail")
    );
    assert!(json_body(request(host, "GET", "/status", ""))["error"].is_null());
    project["drawings"][1]["dimensions"][0]["axis"] = json!("x");
    fs::write(&file, serde_json::to_vec(&project).unwrap()).unwrap();
    let updated = live_scene(host);
    assert_ne!(updated["revision"], initial["revision"]);
    assert_eq!(updated["dimensionWarnings"], json!([]));
    assert!(
        updated["dimensions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["drawing"] == "edge_measure" && d["value"] == 100.)
    );
}
