use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn cli(dir: &Path, args: &[&str]) -> (bool, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        serde_json::from_slice(&out.stdout).unwrap(),
    )
}

fn project() -> Value {
    json!({"format":"cadex/1","units":"mm",
    "parts":[{"id":"blank","features":[{"id":"stock","op":"box","size":[26,17,9]},
        {"id":"pilot","op":"holes","diameter":4,"centers":[[6,7,0]]}]}],
    "drawings":[
        {"id":"z_install","ref":"blank","title":"Drill jig","number":"DJ-001","revision":"C",
         "paper":"A4","orientation":"portrait","notes":["Ream after fitting."],"scale":1},
        {"id":"a_detail","ref":"blank","title":"Bore section","number":"DJ-015","revision":"B",
         "paper":[386,234],"section":{"axis":"y","at":7},"sheet_number":2,"sheet_count":4},
        {"id":"m_fab","ref":"blank","title":"Machine blank","number":"DJ-002","revision":"A",
         "paper":"A3","scale":2}
    ]})
}

fn save(path: &Path, p: &Value) {
    fs::write(path, serde_json::to_vec(p).unwrap()).unwrap();
}

struct Page {
    media: [f64; 4],
    stream: String,
}

#[test]
fn machining_charts_match_their_original_vectors_and_keep_continuations() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut design: Value =
        serde_json::from_str(include_str!("../examples/drill-block.json")).unwrap();
    // Six stages on the original chart plus 20 clean through holes force a second page.
    let centers: Vec<_> = (0..20).map(|i| json!([4 + i * 3, 22, 16])).collect();
    design["parts"][0]["features"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"vent_row","op":"holes","axis":[0,0,-1],"diameter":1,"centers":centers}));
    save(&dir.join("p.json"), &design);
    let (ok, report) = cli(
        dir,
        &["drawing-book", "p.json", "full.pdf", "--include-setups"],
    );
    assert!(ok, "{report}");
    let book = read_pages(&dir.join("full.pdf"));
    assert_eq!(book.len(), 5);
    assert_eq!(report["result"]["pages"][0]["drawing"], "block_sheet");
    for (offset, setup) in [(1, "top_setup"), (3, "installed_setup")] {
        let (ok, msg) = cli(dir, &["hole-map", "p.json", setup, "--pdf", "one.pdf"]);
        assert!(ok, "{msg}");
        let individual = read_pages(&dir.join("one.pdf"));
        assert_eq!(individual.len(), 2);
        for (n, page) in individual.iter().enumerate() {
            let item = &report["result"]["pages"][offset + n];
            assert_eq!(item["page"], offset + n + 1);
            assert_eq!(item["setup"], setup);
            assert_eq!(item["setup_page"], n + 1);
            assert_eq!(item["setup_page_count"], 2);
            assert_eq!(book[offset + n].stream, page.stream);
            assert_eq!(book[offset + n].media, page.media);
        }
    }
    design["drawings"] = json!([]);
    save(&dir.join("p.json"), &design);
    let (ok, report) = cli(
        dir,
        &["drawing-book", "p.json", "charts.pdf", "--include-setups"],
    );
    assert!(ok, "{report}");
    assert_eq!(report["result"]["page_count"], 4);
}

// Resolve the page tree and content streams using the physical xref offsets,
// independently of the writer's order or object-number allocation.
fn read_pages(path: &Path) -> Vec<Page> {
    let doc = fs::read_to_string(path).unwrap();
    let xref: usize = doc
        .rsplit_once("startxref\n")
        .unwrap()
        .1
        .lines()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let mut entries = doc[xref..].lines();
    assert_eq!(entries.next(), Some("xref"));
    let count: usize = entries
        .next()
        .unwrap()
        .strip_prefix("0 ")
        .unwrap()
        .parse()
        .unwrap();
    assert!(entries.next().unwrap().starts_with("0000000000 65535 f"));
    let mut objects = vec![""];
    for index in 1..count {
        let entry = entries.next().unwrap();
        let offset: usize = entry[..10].parse().unwrap();
        let header = format!("{index} 0 obj\n");
        let body = doc[offset..]
            .strip_prefix(&header)
            .unwrap()
            .split_once("\nendobj\n")
            .unwrap()
            .0;
        objects.push(body);
    }
    let pages = objects
        .iter()
        .find(|s| s.contains("/Type /Pages "))
        .unwrap();
    let kids = pages
        .split_once("/Kids [")
        .unwrap()
        .1
        .split_once(']')
        .unwrap()
        .0
        .split_whitespace()
        .collect::<Vec<_>>();
    assert_eq!(kids.len() % 3, 0);
    let count = kids.len() / 3;
    assert!(pages.contains(&format!("/Count {count} ")));
    kids.chunks_exact(3)
        .map(|reference| {
            let obj = objects[reference[0].parse::<usize>().unwrap()];
            assert!(obj.contains("/Type /Page "));
            let media = obj
                .split_once("/MediaBox [")
                .unwrap()
                .1
                .split_once(']')
                .unwrap()
                .0
                .split_whitespace()
                .map(|s| s.parse::<f64>().unwrap())
                .collect::<Vec<_>>()
                .try_into()
                .unwrap();
            let contents = obj
                .split_once("/Contents ")
                .unwrap()
                .1
                .split_whitespace()
                .next()
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let (dict, stream_tail) = objects[contents].split_once("\nstream\n").unwrap();
            let len = dict
                .split_once("/Length ")
                .unwrap()
                .1
                .split_whitespace()
                .next()
                .unwrap()
                .parse::<usize>()
                .unwrap();
            assert_eq!(&stream_tail[len..], "endstream");
            Page {
                media,
                stream: stream_tail[..len].to_owned(),
            }
        })
        .collect()
}

#[test]
fn mixed_papers_follow_authored_order_or_explicit_ids_and_match_individual_vectors() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let p = project();
    save(&dir.join("project.json"), &p);
    let (ok, reply) = cli(dir, &["drawing-book", "project.json", "deep/book.pdf"]);
    assert!(ok, "{reply}");
    let report = &reply["result"];
    assert_eq!(report["page_count"], 3);
    let ids = ["z_install", "a_detail", "m_fab"];
    let sizes = [[210., 297.], [386., 234.], [420., 297.]];
    let book = read_pages(&dir.join("deep/book.pdf"));
    for (index, page) in book.iter().enumerate() {
        let record = &report["pages"][index];
        let id = ids[index];
        assert_eq!(record["drawing"], id);
        assert_eq!(record["page"], index + 1);
        assert_eq!(record["size_mm"], json!(sizes[index]));
        let stamp = format!(
            "({}    REV {})",
            record["number"].as_str().unwrap(),
            record["revision"].as_str().unwrap()
        );
        assert!(page.stream.contains(&stamp), "{stamp}");
        assert!(
            page.stream.contains(" m\n")
                && page.stream.contains(" l\n")
                && page.stream.contains(" Tf ")
        );
        for (extent, expected) in page.media[2..].iter().zip(sizes[index]) {
            let actual_mm = extent * 25.4 / 72.;
            assert!((actual_mm - expected).abs() < 0.00001);
        }
        let (ok, single) = cli(dir, &["export", "project.json", id, "single.pdf"]);
        assert!(ok, "{single}");
        let pages = read_pages(&dir.join("single.pdf"));
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].media, page.media);
        assert_eq!(pages[0].stream, page.stream);
    }
    assert!(book[1].stream.contains("Sheet 2/4"));
    let (ok, reply) = cli(
        dir,
        &[
            "drawing-book",
            "project.json",
            "subset.pdf",
            "--sheet",
            "m_fab",
            "--sheet",
            "z_install",
        ],
    );
    assert!(ok, "{reply}");
    let subset = read_pages(&dir.join("subset.pdf"));
    assert_eq!(subset.len(), 2);
    assert_eq!(subset[0].stream, book[2].stream);
    assert_eq!(subset[1].stream, book[0].stream);
    let (ok, reply) = cli(
        dir,
        &[
            "drawing-book",
            "project.json",
            "one.pdf",
            "--sheet",
            "m_fab",
        ],
    );
    assert!(ok, "{reply}");
    assert_eq!(
        fs::read(dir.join("one.pdf")).unwrap(),
        fs::read(dir.join("single.pdf")).unwrap()
    );
}

#[test]
fn invalid_selections_sheets_and_late_encoding_errors_preserve_issued_file() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = dir.join("project.json");
    let path = dir.join("book.pdf");
    let original = b"previously issued drawings";
    fs::write(&path, original).unwrap();
    let p = project();
    save(&source, &p);
    for (args, expected) in [
        (vec!["--sheet", "missing"], "Unknown drawing missing"),
        (
            vec!["--sheet", "m_fab", "--sheet", "m_fab"],
            "selected more than once",
        ),
        (vec!["--sheet"], "--sheet"),
    ] {
        let mut cmd = vec!["drawing-book", "project.json", "book.pdf"];
        cmd.extend(args);
        let (ok, err) = cli(dir, &cmd);
        assert!(
            !ok && err["error"].as_str().unwrap().contains(expected),
            "{err}"
        );
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    let mut wrong = p.clone();
    wrong["drawings"][2]["id"] = json!("z_install");
    save(&source, &wrong);
    let (ok, err) = cli(dir, &["drawing-book", "project.json", "book.pdf"]);
    assert!(
        !ok && err["error"].as_str().unwrap().contains("Duplicate id"),
        "{err}"
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    for (key, value, expected) in [
        ("title", json!("Water 水"), "PDF font"),
        ("paper", json!([6000, 220]), "5080"),
        ("paper", json!([200]), "Drawing paper"),
        ("paper", json!([20, 20]), "paper"),
        ("orientation", json!("tilted"), "orientation"),
    ] {
        let mut bad = p.clone();
        bad["drawings"][2][key] = value;
        save(&source, &bad);
        let (ok, err) = cli(dir, &["drawing-book", "project.json", "book.pdf"]);
        let msg = err["error"].as_str().unwrap();
        assert!(
            !ok && msg.contains("page 3 (m_fab)") && msg.contains(expected),
            "{err}"
        );
        assert_eq!(fs::read(&path).unwrap(), original);
        let (ok, reply) = cli(
            dir,
            &[
                "drawing-book",
                "project.json",
                "subset.pdf",
                "--sheet",
                "z_install",
            ],
        );
        assert!(ok, "{reply}");
    }
    let mut empty = p.clone();
    empty["drawings"] = json!([]);
    save(&source, &empty);
    let (ok, err) = cli(dir, &["drawing-book", "project.json", "book.pdf"]);
    assert!(
        !ok && err["error"].as_str().unwrap().contains("no drawings"),
        "{err}"
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    save(&dir.join("project.pdf"), &p);
    let (ok, err) = cli(dir, &["drawing-book", "project.pdf", "project.pdf"]);
    assert!(
        !ok && err["error"].as_str().unwrap().contains("overwrite project"),
        "{err}"
    );
    let (ok, err) = cli(dir, &["drawing-book", "project.pdf", "book.svg"]);
    assert!(
        !ok && err["error"].as_str().unwrap().contains(".pdf"),
        "{err}"
    );
    assert!(!dir.join("book.svg").exists());
    assert_eq!(
        fs::read(dir.join("project.pdf")).unwrap(),
        serde_json::to_vec(&p).unwrap()
    );
}
