//! `rustyeq.exe --mcp`: the app as a Model Context Protocol server over standard input and output, so that an AI
//! assistant can read the tone, change it, and look at what is playing. No window, no port.
//!
//! It works on the same two things the window does: the settings file, and the tone file Equalizer APO reads. Every
//! change goes through the model, so it is clamped and gets its preamp exactly as a change by hand does. The server
//! never takes Equalizer APO's configuration over: that stays something the person does in the window.

use std::io::{BufRead, Write};
use std::path::PathBuf;

use eq_core::filter::Kind;
use eq_core::tone::{Band, Role};
use eq_win::{Apo, Owner};
use serde_json::{Value, json};

use crate::model::{Engine, Knob, Model, SpeakerChoice};
use crate::settings::{Headphone, Settings};

/// The versions of the protocol this server speaks, newest first. A client that asks for one of them gets it.
const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

pub struct Server {
    pub config_dir: PathBuf,
    pub apo: Option<Apo>,
    /// rustyeq's own engine is on a device: the tone is written for it too.
    pub own_engine: bool,
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Peak => "peak",
        Kind::LowShelf => "low_shelf",
        Kind::HighShelf => "high_shelf",
        Kind::HighPass => "high_pass",
        Kind::LowPass => "low_pass",
    }
}

fn kind_of(name: &str) -> Option<Kind> {
    [Kind::Peak, Kind::LowShelf, Kind::HighShelf, Kind::HighPass, Kind::LowPass].into_iter().find(|k| kind_name(*k) == name)
}

/// A number for an assistant to read: two decimals, not the noise of a float.
fn tidy(v: f32) -> f64 {
    (v as f64 * 100.0).round() / 100.0
}

/// The lines an assistant's settings need to start this program as its tool.
pub fn client_config() -> String {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "rustyeq.exe".into());
    serde_json::to_string_pretty(&json!({ "mcpServers": { "rustyeq": { "command": exe, "args": ["--mcp"] } } })).unwrap_or_default()
}

/// The device Windows plays through, and whether what is written can be heard on it at all.
fn output_device(model: &Model) -> Value {
    let outputs = eq_win::devices::outputs();
    json!({
        "name": outputs.default_device().map(|d| d.name.clone()),
        "equalizer_apo": outputs.coverage() == eq_win::devices::Coverage::Covered,
        "restart_needed": eq_win::devices::restart_pending(model.apo_changed_boot, eq_win::devices::boot_time()),
    })
}

fn tools() -> Value {
    let object = |properties: Value| json!({ "type": "object", "properties": properties });
    json!([
        {
            "name": "get_tone",
            "description": "Read the current state of rustyeq, a system-wide equalizer for Windows: whether the tone is on, the Bas (bass) and Tiz (treble) knobs in dB, the stereo width, every band (kind, Hz, dB, Q), the output device (speakers or headphones, and whether a headphone correction is applied), the automatic preamp, the resulting curve as numbers, and output_device: the device Windows plays through and whether Equalizer APO is on it (when equalizer_apo is false, or restart_needed is true, nothing rustyeq writes is heard: tell the person to open the Equalizer APO menu in rustyeq and choose the device, then restart). Call this before changing anything.",
            "inputSchema": object(json!({}))
        },
        {
            "name": "set_tone",
            "description": "Change the tone. Give only what should change. bass_db and treble_db are the two knobs (-12 to 12 dB). width widens the stereo image (0 to 1.5). points replaces every band the user added (not the two knob bands): each has kind (peak, low_shelf, high_shelf, high_pass, low_pass), hz (20 to 20000), db (-15 to 15, ignored for the two passes) and q (0.3 to 12, a peak's narrowness). enabled switches the whole tone on or off. The preamp is recomputed so that nothing clips: a large boost makes everything quieter. Returns the new state.",
            "inputSchema": object(json!({
                "bass_db": { "type": "number" },
                "treble_db": { "type": "number" },
                "width": { "type": "number" },
                "enabled": { "type": "boolean" },
                "points": { "type": "array", "items": { "type": "object", "properties": { "kind": { "type": "string", "enum": ["peak", "low_shelf", "high_shelf", "high_pass", "low_pass"] }, "hz": { "type": "number" }, "db": { "type": "number" }, "q": { "type": "number" } }, "required": ["kind", "hz"] } }
            }))
        },
        { "name": "list_tones", "description": "List the tones that can be applied by name: the built-in ones and those the user saved.", "inputSchema": object(json!({})) },
        {
            "name": "apply_tone",
            "description": "Replace the current tone with a built-in or saved one, by its name from list_tones.",
            "inputSchema": json!({ "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"] })
        },
        {
            "name": "save_tone",
            "description": "Save the current tone under a name, so that it can be applied again later.",
            "inputSchema": json!({ "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"] })
        },
        {
            "name": "search_outputs",
            "description": "Search measured headphones (about 6000 models, from AutoEq) and loudspeakers (about 1100, from spinorama.org) by name. Needs the internet the first time. Returns names, kinds and sources, for set_output.",
            "inputSchema": json!({ "type": "object", "properties": { "query": { "type": "string" } }, "required": ["query"] })
        },
        {
            "name": "set_output",
            "description": "Say what the person listens on. name: a headphone or loudspeaker model from search_outputs; its published correction is fetched and applied under the tone. speaker: \"unknown\" for none. lowest_hz: for loudspeakers that are not in the list, the -3 dB frequency printed on their box. correction: switch the correction on or off without changing the model.",
            "inputSchema": object(json!({ "name": { "type": "string" }, "speaker": { "type": "string" }, "lowest_hz": { "type": "number" }, "correction": { "type": "boolean" } }))
        },
        {
            "name": "get_playing_sound",
            "description": "Listen for about a second to what the computer is playing and return its level in 31 bands from 20 Hz to 20 kHz (dB relative to full scale): as it comes out, and as it was before the tone was applied. Nothing is recorded or kept. Use it to see what the music contains before suggesting a change.",
            "inputSchema": object(json!({}))
        }
    ])
}

impl Server {
    /// The server for this machine: the real settings folder and Equalizer APO, or the stand-ins the environment names.
    pub fn from_environment() -> Server {
        let apo = match std::env::var_os("RUSTYEQ_APO_DIR") {
            Some(dir) if dir == "none" => None,
            Some(dir) => Some(Apo::at(dir.clone().into(), dir.into())),
            None => Apo::find(),
        };
        // the own engine is looked at only on the real machine, never beside stand-in folders
        let own_engine = std::env::var_os("RUSTYEQ_APO_DIR").is_none() && crate::own_engine::in_use(&crate::own_engine::status());
        Server { config_dir: crate::settings::dir(), apo, own_engine }
    }

    fn engine(&self) -> Engine {
        match self.apo.as_ref().map(Apo::owner) {
            None => Engine::Missing,
            Some(Ok(Owner::Ours)) => Engine::Ready,
            Some(Ok(_)) => Engine::NotOurs,
            Some(Err(e)) => Engine::WriteFailed(e.to_string()),
        }
    }

    fn model(&self) -> Model {
        let mut m = Model::new(&Settings::load_from(&self.config_dir), self.engine(), eq_win::output_sample_rate());
        m.own_engine = self.own_engine;
        m
    }

    /// Writes the tone for the engine and remembers it. Refused, with what the person has to do, when the engine is
    /// not rustyeq's to write to.
    fn commit(&self, model: &Model) -> Result<(), String> {
        if model.own_engine {
            crate::own_engine::write_program(&model.program()).map_err(|e| format!("the tone could not be written for rustyeq's engine: {e}"))?;
            if let (Engine::Ready, Some(apo)) = (&model.engine, &self.apo) {
                apo.write_tone(&model.text()).map_err(|e| format!("the tone could not be written: {e}"))?;
            }
            return model.settings().save_in(&self.config_dir).map_err(|e| format!("the settings could not be saved: {e}"));
        }
        if !model.use_apo {
            return Err("rustyeq's engine is not installed yet. Ask the person to open rustyeq and press \"Install rustyeq's engine\" (or to turn Equalizer APO on in its Settings); nothing was changed.".into());
        }
        let apo = match (&model.engine, &self.apo) {
            (Engine::Ready, Some(apo)) => apo,
            (Engine::Missing, _) | (_, None) => return Err("Equalizer APO is not installed on this computer. rustyeq needs it: https://sourceforge.net/projects/equalizerapo/".into()),
            (Engine::NotOurs, _) => return Err("Equalizer APO has not been handed to rustyeq yet. Ask the person to open rustyeq and press \"Tonu aç\"; nothing was changed.".into()),
            (Engine::WriteFailed(e), _) => return Err(format!("Equalizer APO's folder could not be read: {e}")),
        };
        apo.write_tone(&model.text()).map_err(|e| format!("the tone could not be written: {e}"))?;
        model.settings().save_in(&self.config_dir).map_err(|e| format!("the settings could not be saved: {e}"))
    }

    fn state(&self, model: &Model) -> Value {
        let fs = model.device_rate().unwrap_or(48000.0);
        let response = model.shown_chain_at_rest().response(fs);
        let curve: Vec<Value> = (0..31)
            .map(|i| 20.0 * 1000f64.powf(i as f64 / 30.0))
            .map(|hz| json!({ "hz": hz.round(), "tone_db": (response.gain_db(hz) * 10.0).round() / 10.0, "correction_db": (response.pre_gain_db(hz) * 10.0).round() / 10.0 }))
            .collect();
        let output = match (&model.headphone, &model.speaker) {
            (Some(h), _) => json!({ "kind": if h.speakers { "speakers" } else { "headphones" }, "name": h.name, "measured_by": h.source, "correction_on": model.correction_on, "correction_from": if h.speakers { "spinorama.org (CC BY-NC-SA 4.0)" } else { "AutoEq (Jaakko Pasanen)" } }),
            (None, Some(_)) => json!({ "kind": "speakers", "name": model.speaker_label(), "plays_down_to_hz": model.limit_hz().map(tidy) }),
            (None, None) => json!({ "kind": "unknown" }),
        };
        json!({
            "enabled": model.tone.enabled,
            "bass_db": tidy(model.knob(Knob::Bass)),
            "treble_db": tidy(model.knob(Knob::Treble)),
            "width": tidy(model.knob(Knob::Width)),
            "bands": model.tone.bands.iter().map(|b| json!({
                "kind": kind_name(b.kind), "hz": tidy(b.freq), "db": tidy(b.gain_db), "q": tidy(b.q),
                "knob": b.role.map(|r| if r == Role::Bass { "bass" } else { "treble" }),
            })).collect::<Vec<_>>(),
            "output": output,
            "preamp_db": tidy(model.preamp_db()),
            "tone_name": model.tone_name,
            "output_device": output_device(model),
            "engine": match model.engine { Engine::Ready => "ready", Engine::NotOurs => "not handed to rustyeq yet", Engine::Missing => "Equalizer APO is not installed", Engine::WriteFailed(_) => "Equalizer APO's folder cannot be read" },
            "curve": curve,
        })
    }

    fn call(&self, name: &str, args: &Value) -> Result<Value, String> {
        let number = |key: &str| args.get(key).and_then(Value::as_f64).map(|v| v as f32).filter(|v| v.is_finite());
        let text = |key: &str| args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
        let mut model = self.model();
        match name {
            "get_tone" => Ok(self.state(&model)),
            "set_tone" => {
                if let Some(v) = number("bass_db") {
                    model.set_knob(Knob::Bass, v);
                }
                if let Some(v) = number("treble_db") {
                    model.set_knob(Knob::Treble, v);
                }
                if let Some(v) = number("width") {
                    model.set_knob(Knob::Width, v);
                }
                if let Some(points) = args.get("points").and_then(Value::as_array) {
                    let mut bands = Vec::new();
                    for p in points {
                        let kind = p.get("kind").and_then(Value::as_str).and_then(kind_of).ok_or("every point needs a kind: peak, low_shelf, high_shelf, high_pass or low_pass")?;
                        let hz = p.get("hz").and_then(Value::as_f64).ok_or("every point needs hz")? as f32;
                        let db = p.get("db").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                        let q = p.get("q").and_then(Value::as_f64).unwrap_or(if kind == Kind::Peak { 1.4 } else { 0.71 }) as f32;
                        bands.push(Band { kind, freq: hz, gain_db: db, q, role: None });
                    }
                    model.set_points(bands);
                }
                if let Some(on) = args.get("enabled").and_then(Value::as_bool) {
                    model.set_enabled(on);
                }
                self.commit(&model)?;
                Ok(self.state(&model))
            }
            "list_tones" => {
                let tones = crate::tones::built_in(model.speaker.as_ref()).into_iter().chain(crate::tones::load_user_in(&self.config_dir.join("tones")));
                Ok(json!({ "tones": tones.map(|t| json!({ "name": t.name, "built_in": t.built_in })).collect::<Vec<_>>(), "current": model.tone_name }))
            }
            "apply_tone" => {
                let wanted = text("name").ok_or("name is needed")?;
                let tone = crate::tones::built_in(model.speaker.as_ref())
                    .into_iter()
                    .chain(crate::tones::load_user_in(&self.config_dir.join("tones")))
                    .find(|t| t.name.to_lowercase() == wanted.to_lowercase())
                    .ok_or_else(|| format!("there is no tone named \"{wanted}\"; list_tones gives the names"))?;
                model.apply_tone(&tone.name, &tone.tone);
                self.commit(&model)?;
                Ok(self.state(&model))
            }
            "save_tone" => {
                let name = text("name").ok_or("name is needed")?;
                crate::tones::save_user_in(&self.config_dir.join("tones"), &name, &model.tone).map_err(|e| format!("the tone could not be saved: {e}"))?;
                model.tone_name = Some(name.clone());
                model.settings().save_in(&self.config_dir).map_err(|e| e.to_string())?;
                Ok(json!({ "saved": name }))
            }
            "search_outputs" => {
                let query = text("query").ok_or("query is needed")?;
                let list = crate::autoeq::index_at(&self.config_dir.join("autoeq")).map_err(|e| format!("AutoEq's list could not be fetched: {e}"))?;
                let found: Vec<Value> = eq_core::autoeq::search(&list, &query, 10).into_iter().map(|e| json!({ "name": e.name, "kind": if e.speakers { "speakers" } else { "headphones" }, "source": e.source })).collect();
                Ok(json!({ "found": found, "from": "headphones: AutoEq (Jaakko Pasanen), https://github.com/jaakkopasanen/AutoEq; speakers: spinorama.org (measurement data CC BY-NC-SA 4.0)" }))
            }
            "set_output" => {
                if let Some(wanted) = text("name").or_else(|| text("headphones")) {
                    let dir = self.config_dir.join("autoeq");
                    let list = crate::autoeq::index_at(&dir).map_err(|e| format!("AutoEq's list could not be fetched: {e}"))?;
                    let entry = list
                        .iter()
                        .find(|e| e.name.to_lowercase() == wanted.to_lowercase())
                        .or_else(|| eq_core::autoeq::search(&list, &wanted, 1).into_iter().next())
                        .ok_or_else(|| format!("nothing named \"{wanted}\" in the lists; search_outputs finds the names"))?;
                    let correction = crate::autoeq::correction_at(&dir, entry).map_err(|e| format!("the correction for {} could not be fetched: {e}", entry.name))?;
                    let measured = crate::autoeq::measurement_at(&dir, entry);
                    let source = if entry.speakers { correction.measured_by.clone().unwrap_or_else(|| "spinorama.org".into()) } else { entry.source.clone() };
                    model.set_headphone(Headphone { name: entry.name.clone(), source, path: entry.path.clone(), bands: correction.bands, speakers: entry.speakers, measured });
                } else if let Some(speaker) = text("speaker") {
                    model.set_speaker(if speaker == "unknown" { SpeakerChoice::Unknown } else { SpeakerChoice::BuiltIn(speaker) });
                } else if let Some(f3_hz) = number("lowest_hz") {
                    model.set_speaker(SpeakerChoice::Custom { f3_hz });
                }
                if let Some(on) = args.get("correction").and_then(Value::as_bool) {
                    model.set_correction(on);
                }
                self.commit(&model)?;
                Ok(self.state(&model))
            }
            "get_playing_sound" => playing_sound(&model),
            other => Err(format!("there is no tool named \"{other}\"")),
        }
    }

    /// One message in, at most one message out (a notification gets none).
    pub fn handle(&self, line: &str) -> Option<String> {
        let reply = |id: &Value, body: Value| {
            let mut message = json!({ "jsonrpc": "2.0", "id": id });
            message.as_object_mut().expect("an object").extend(body.as_object().cloned().unwrap_or_default());
            Some(message.to_string())
        };
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return reply(&Value::Null, json!({ "error": { "code": -32700, "message": "the message is not JSON" } }));
        };
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let params = message.get("params").cloned().unwrap_or(json!({}));
        // a message without an id is a notification: it is taken in and not answered
        let id = message.get("id")?;
        match method {
            "initialize" => {
                let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
                let version = VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]);
                reply(id, json!({ "result": {
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "rustyeq", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": "rustyeq is a system-wide tone control for Windows on top of Equalizer APO. Read the state with get_tone before changing it; changes are heard at once, unless get_tone says output_device.equalizer_apo is false. Boosts cost loudness, because the preamp keeps the sound from clipping: prefer small changes and cuts."
                } }))
            }
            "ping" => reply(id, json!({ "result": {} })),
            "tools/list" => reply(id, json!({ "result": { "tools": tools() } })),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                let (text, failed) = match self.call(name, &args) {
                    Ok(value) => (serde_json::to_string_pretty(&value).unwrap_or_default(), false),
                    Err(e) => (e, true),
                };
                reply(id, json!({ "result": { "content": [{ "type": "text", "text": text }], "isError": failed } }))
            }
            other => reply(id, json!({ "error": { "code": -32601, "message": format!("unknown method: {other}") } })),
        }
    }
}

/// About a second of what the computer is playing, as levels per band: as heard, and with the tone taken back out.
fn playing_sound(model: &Model) -> Result<Value, String> {
    let listen = eq_win::Loopback::start().map_err(|e| format!("the playing sound could not be listened to: {e}"))?;
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let samples = listen.latest(eq_core::spectrum::Analyzer::SIZE);
    if samples.is_empty() {
        return Ok(json!({ "playing": false, "note": "nothing is playing right now" }));
    }
    let mut analyzer = eq_core::spectrum::Analyzer::new(listen.rate().max(8000) as f32, 31);
    let heard = analyzer.feed(&samples, 1.0).to_vec();
    let response = model.shown_chain_at_rest().response(listen.rate().max(8000) as f64);
    let preamp = model.preamp_db();
    let bands: Vec<Value> = analyzer
        .centres()
        .iter()
        .zip(&heard)
        .map(|(hz, level)| {
            let applied = (response.gain_db(*hz as f64) + response.pre_gain_db(*hz as f64)) as f32 + preamp;
            json!({ "hz": hz.round(), "out_db": level.round(), "before_tone_db": (level - applied).round() })
        })
        .collect();
    Ok(json!({ "playing": true, "bands": bands, "note": "dB relative to full scale; out_db is what leaves the computer, before_tone_db is the same sound without rustyeq's tone and preamp" }))
}

/// Serves until standard input closes.
pub fn run() {
    let server = Server::from_environment();
    let (stdin, mut stdout) = (std::io::stdin(), std::io::stdout());
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = server.handle(&line) {
            if writeln!(stdout, "{answer}").and_then(|_| stdout.flush()).is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server over two empty folders, with Equalizer APO's stand-in already handed to rustyeq or not.
    fn server(ours: bool) -> (tempfile::TempDir, tempfile::TempDir, Server) {
        let (config, apo) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(apo.path().join("config.txt"), if ours { "Include: rustyeq.txt\r\n" } else { "Include: peace.txt\r\n" }).unwrap();
        // these tests write for Equalizer APO: it is used, as Settings would have it
        Settings { use_apo: true, ..Settings::default() }.save_in(config.path()).unwrap();
        let server = Server { config_dir: config.path().to_owned(), apo: Some(Apo::at(apo.path().to_owned(), apo.path().to_owned())), own_engine: false };
        (config, apo, server)
    }

    fn ask(server: &Server, message: Value) -> Value {
        serde_json::from_str(&server.handle(&message.to_string()).expect("an answer")).unwrap()
    }

    fn call(server: &Server, name: &str, arguments: Value) -> (Value, bool) {
        let answer = ask(server, json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": name, "arguments": arguments } }));
        let text = answer["result"]["content"][0]["text"].as_str().unwrap().to_owned();
        (serde_json::from_str(&text).unwrap_or(Value::String(text)), answer["result"]["isError"].as_bool().unwrap())
    }

    #[test]
    fn the_handshake_is_answered_and_notifications_are_not() {
        let (_c, _a, s) = server(true);
        let hello = ask(&s, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": { "name": "t", "version": "0" } } }));
        assert_eq!(hello["result"]["protocolVersion"], "2025-03-26", "a version we speak is the one we answer with");
        assert_eq!((hello["id"].clone(), hello["result"]["serverInfo"]["name"].clone()), (json!(1), json!("rustyeq")));
        assert!(hello["result"]["capabilities"]["tools"].is_object());
        let newer = ask(&s, json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "2099-01-01" } }));
        assert_eq!(newer["result"]["protocolVersion"], VERSIONS[0], "one we do not know gets our newest");
        assert_eq!(s.handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string()), None);
        assert_eq!(ask(&s, json!({ "jsonrpc": "2.0", "id": "p", "method": "ping" }))["result"], json!({}));
        assert_eq!(ask(&s, json!({ "jsonrpc": "2.0", "id": 3, "method": "no/such" }))["error"]["code"], -32601);
        let broken: Value = serde_json::from_str(&s.handle("{not json").unwrap()).unwrap();
        assert_eq!(broken["error"]["code"], -32700);
    }

    #[test]
    fn every_tool_is_listed_with_what_it_takes() {
        let (_c, _a, s) = server(true);
        let list = ask(&s, json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }));
        let tools = list["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["get_tone", "set_tone", "list_tones", "apply_tone", "save_tone", "search_outputs", "set_output", "get_playing_sound"]);
        for t in tools {
            assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
            assert!(t["description"].as_str().unwrap().len() > 40, "{}", t["name"]);
        }
    }

    #[test]
    fn with_no_engine_of_rustyeq_installed_nothing_is_changed_and_the_answer_says_why() {
        let (config, apo, s) = server(true);
        Settings::default().save_in(config.path()).unwrap(); // Equalizer APO not used, the engine not installed
        let (answer, failed) = call(&s, "set_tone", json!({ "bass_db": 3 }));
        assert!(failed && answer.to_string().contains("Install rustyeq's engine"), "{answer}");
        assert!(!apo.path().join("rustyeq.txt").exists());
    }

    #[test]
    fn a_change_is_written_for_the_engine_and_remembered_like_one_made_by_hand() {
        let (config, apo, s) = server(true);
        let (before, failed) = call(&s, "get_tone", json!({}));
        assert!(!failed);
        assert_eq!((before["bass_db"].clone(), before["engine"].clone(), before["output"]["kind"].clone()), (json!(0.0), json!("ready"), json!("unknown")));
        let (after, failed) = call(&s, "set_tone", json!({ "bass_db": 40, "width": 1, "points": [{ "kind": "peak", "hz": 1000, "db": -99, "q": 2 }, { "kind": "low_pass", "hz": 9000, "db": 5 }] }));
        assert!(!failed, "{after}");
        assert_eq!(after["bass_db"], 12.0, "kept inside what a hand could set");
        let bands = after["bands"].as_array().unwrap();
        assert!(bands.iter().any(|b| b["kind"] == "peak" && b["hz"] == 1000.0 && b["db"] == -15.0 && b["q"] == 2.0));
        assert!(bands.iter().any(|b| b["kind"] == "low_pass" && b["db"] == 0.0), "a pass takes no gain");
        assert!(after["output_device"]["equalizer_apo"].is_boolean(), "and says whether it can be heard: {}", after["output_device"]);
        assert!(after["preamp_db"].as_f64().unwrap() < -11.0, "and the preamp answers the boost: {}", after["preamp_db"]);
        let written = std::fs::read_to_string(apo.path().join("rustyeq.txt")).unwrap();
        assert!(written.contains("Gain 12 dB") && written.contains("Filter: ON PK Fc 1000 Hz Gain -15 dB Q 2") && written.contains("Filter: ON LP Fc 9000 Hz"), "{written}");
        assert_eq!(eq_core::config::validate(&written), Ok(()));
        // what the next call (or the window) starts from
        let (again, _) = call(&s, "get_tone", json!({}));
        assert_eq!((again["bass_db"].clone(), again["width"].clone()), (json!(12.0), json!(1.0)));
        assert!(config.path().join("settings.toml").exists());
        let (off, _) = call(&s, "set_tone", json!({ "enabled": false }));
        assert_eq!(off["enabled"], false);
        assert!(!std::fs::read_to_string(apo.path().join("rustyeq.txt")).unwrap().contains("Filter:"), "switched off, nothing is applied");
    }

    #[test]
    fn nothing_is_changed_on_a_machine_that_has_not_handed_the_engine_over() {
        let (config, apo, s) = server(false);
        let settings_before = std::fs::read_to_string(config.path().join("settings.toml")).unwrap();
        let (said, failed) = call(&s, "set_tone", json!({ "bass_db": 6 }));
        assert!(failed);
        assert!(said.as_str().unwrap().contains("Tonu aç"), "it says what the person has to do: {said}");
        assert!(!apo.path().join("rustyeq.txt").exists());
        assert_eq!(std::fs::read_to_string(config.path().join("settings.toml")).unwrap(), settings_before, "the settings are not touched");
        assert_eq!(std::fs::read_to_string(apo.path().join("config.txt")).unwrap(), "Include: peace.txt\r\n", "and the engine's own file is never touched");
        let (state, failed) = call(&s, "get_tone", json!({}));
        assert!(!failed && state["engine"] == "not handed to rustyeq yet", "reading still works");
        let none = Server { config_dir: config.path().to_owned(), apo: None, own_engine: false };
        assert!(call(&none, "set_tone", json!({ "bass_db": 6 })).0.as_str().unwrap().contains("not installed"));
    }

    #[test]
    fn tones_are_listed_saved_and_applied_by_name() {
        let (_c, _a, s) = server(true);
        call(&s, "set_tone", json!({ "treble_db": 3 }));
        let (saved, failed) = call(&s, "save_tone", json!({ "name": "Parlak" }));
        assert!(!failed, "{saved}");
        let (list, _) = call(&s, "list_tones", json!({}));
        let names: Vec<&str> = list["tones"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"Parlak") && names.len() > 1, "{names:?}");
        call(&s, "set_tone", json!({ "treble_db": -6 }));
        let (applied, failed) = call(&s, "apply_tone", json!({ "name": "parlak" }));
        assert!(!failed && applied["treble_db"] == 3.0 && applied["tone_name"] == "Parlak", "{applied}");
        assert!(call(&s, "apply_tone", json!({ "name": "yok böyle" })).1);
        assert!(call(&s, "no_such_tool", json!({})).1);
    }

    #[test]
    fn speakers_are_set_without_the_network() {
        let (_c, _a, s) = server(true);
        let (jbl, failed) = call(&s, "set_output", json!({ "speaker": "jbl-305p-mkii" }));
        assert!(!failed && jbl["output"]["kind"] == "speakers" && jbl["output"]["name"] == "JBL 305P MkII", "{jbl}");
        let (boxed, _) = call(&s, "set_output", json!({ "lowest_hz": 55 }));
        assert_eq!(boxed["output"]["plays_down_to_hz"].as_f64().map(|v| v > 20.0), Some(true), "{boxed}");
        let (unknown, _) = call(&s, "set_output", json!({ "speaker": "unknown" }));
        assert_eq!(unknown["output"]["kind"], "unknown");
    }
}
