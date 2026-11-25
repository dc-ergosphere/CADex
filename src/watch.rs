//! Loopback-only, read-only live model viewer. Selection is ephemeral.
use crate::project::Model;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    net::SocketAddr,
    path::PathBuf,
};
use tiny_http::{Header, Method, Request, Response, Server};

struct State {
    project: PathBuf,
    requested: Option<String>,
    id: String,
    last_attempt: Option<String>,
    revision: String,
    html: String,
    model: Option<Model>,
    selection: Value,
    error: Option<String>,
}
impl State {
    fn load(&mut self) -> Result<()> {
        let bytes = fs::read(&self.project).inspect_err(|_| self.last_attempt = None)?;
        let revision = format!("{:x}", Sha256::digest(&bytes));
        if self.last_attempt.as_ref() == Some(&revision) {
            return Ok(());
        }
        self.last_attempt = Some(revision.clone());
        if self.revision != revision {
            let project = crate::json_io::project(&bytes)?;
            let model = Model::build(&project)?;
            let id = match &self.requested {
                Some(id) => id.as_str(),
                None => {
                    // A parent assembly contains every leaf of its children. Prefer
                    // a root to its single-child subassembly when their sizes tie.
                    crate::design_tree::roots(&project)?
                        .into_iter()
                        .max_by_key(|id| {
                            model
                                .leaves(id)
                                .map_or((0, false), |leaves| (leaves.len(), true))
                        })
                        .context("The project has no part or assembly to view")?
                }
            };
            self.html = crate::viewer::project_html(&project, &model, id, Some(&revision))?;
            self.id = id.to_owned();
            self.model = Some(model);
            self.revision = revision;
            self.selection = Value::Null;
        }
        self.error = None;
        Ok(())
    }
    fn refresh(&mut self) {
        if let Err(e) = self.load() {
            self.error = Some(format!("Rebuild failed: {e:#}"));
            self.selection = Value::Null;
        }
    }
}
fn respond(req: Request, status: u16, kind: &str, body: &str) -> std::io::Result<()> {
    let response = Response::from_data(body.as_bytes().to_vec())
        .with_status_code(status)
        .with_header(Header::from_bytes("Content-Type", kind).unwrap())
        .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap())
        .with_header(Header::from_bytes("X-Content-Type-Options", "nosniff").unwrap());
    req.respond(response)
}
fn selection(req: &mut Request, state: &mut State) -> Result<()> {
    ensure!(
        state.error.is_none(),
        "Project has an unresolved rebuild error"
    );
    let mut bytes = Vec::new();
    req.as_reader().take(8193).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 8192, "Selection too large");
    let payload = crate::json_io::value(&bytes)?;
    ensure!(
        payload["revision"] == state.revision,
        "Stale model selection"
    );
    let item = payload.get("selection").context("Missing selection")?;
    if !item.is_null() {
        let part = item["part"].as_str().context("Expected picked part")?;
        let path = item["occurrence"]
            .as_str()
            .context("Expected picked occurrence")?;
        let index = usize::try_from(item["face_index"].as_u64().context("Expected face index")?)?;
        let point: [f64; 3] = serde_json::from_value(item["point_mm"].clone())?;
        crate::inspection::verify_pick(
            state.model.as_ref().context("Model unavailable")?,
            &state.id,
            path,
            part,
            index,
            point,
        )?;
    }
    state.selection = item.clone();
    Ok(())
}

pub fn run(project: PathBuf, id: String, port: u16) -> Result<()> {
    view(project, Some(id), port, false)
}

fn open_browser(url: &str) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut c = std::process::Command::new("rundll32.exe");
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    command
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|mut child| {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        })
}

pub fn view(project: PathBuf, requested: Option<String>, port: u16, open: bool) -> Result<()> {
    view_with_section(project, requested, port, open, None)
}
pub fn view_with_section(
    project: PathBuf,
    requested: Option<String>,
    port: u16,
    open: bool,
    cut: Option<crate::section::PrincipalCut>,
) -> Result<()> {
    let mut state = State {
        project,
        requested,
        id: String::new(),
        last_attempt: None,
        revision: String::new(),
        html: String::new(),
        model: None,
        selection: Value::Null,
        error: None,
    };
    state.load()?;
    if let Some(cut) = cut {
        cut.validate(
            state
                .model
                .as_ref()
                .context("Expected loaded model")?
                .shape(&state.id)?
                .bounds(),
        )?;
    }
    let server = Server::http(SocketAddr::from(([127, 0, 0, 1], port)))
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let host = server.server_addr().to_string();
    let origin = format!("http://{host}");
    let link = match cut {
        Some(cut) => format!(
            "{origin}/#section={},{},{}",
            cut.axis_name(),
            cut.at,
            cut.side()
        ),
        None => origin.clone(),
    };
    let browser_error = if open {
        open_browser(&link).err().map(|e| e.to_string())
    } else {
        None
    };
    println!(
        "{}",
        json!({"ok":true,"result":{"url":origin,"viewer_url":link,"selection_url":format!("{origin}/selection"),"object":state.id,"revision":state.revision,"browser_error":browser_error}})
    );
    std::io::stdout().flush()?;
    for mut req in server.incoming_requests() {
        let header = |name: &'static str| {
            req.headers()
                .iter()
                .find(|h| h.field.equiv(name))
                .map(|h| h.value.as_str())
        };
        if header("Host") != Some(host.as_str()) || header("Origin").is_some_and(|o| o != origin) {
            let _ = respond(req, 403, "text/plain", "Loopback origin required");
            continue;
        }
        state.refresh();
        match (req.method(), req.url()) {
            (&Method::Get, "/") => {
                let _ = respond(req, 200, "text/html; charset=utf-8", &state.html);
            }
            (&Method::Get, "/status") => {
                let _ = respond(
                    req,
                    200,
                    "application/json",
                    &json!({"revision":state.revision,"error":state.error}).to_string(),
                );
            }
            (&Method::Get, "/selection") => {
                let _=respond(req,200,"application/json",&json!({"object":state.id,"revision":state.revision,"selection":state.selection,"error":state.error}).to_string());
            }
            (&Method::Post, "/selection")
                if header("Origin") == Some(origin.as_str())
                    && header("Content-Type") == Some("application/json") =>
            {
                match selection(&mut req, &mut state) {
                    Ok(()) => {
                        let _ = respond(req, 200, "application/json", "{}");
                    }
                    Err(e) => {
                        let _ = respond(
                            req,
                            400,
                            "application/json",
                            &json!({"error":e.to_string()}).to_string(),
                        );
                    }
                }
            }
            _ => {
                let _ = respond(req, 404, "text/plain", "Unknown endpoint");
            }
        }
    }
    Ok(())
}
