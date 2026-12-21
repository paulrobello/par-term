// adv-driver: attack-surface driver for the adversarial campaign sandbox.
// One subcommand per library surface; every operation is panic-caught so the
// campaign lead can tell a crash (exit 3) from a graceful error (exit codes
// 0/1/2). Built with --features dev-tools,mux; not part of default builds.
#![allow(clippy::too_many_lines)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(op) = args.first() else {
        eprintln!("usage: adv-driver <op> [args...] (adv-driver --list)");
        return ExitCode::from(2);
    };
    let rest: Vec<String> = args[1..].to_vec();

    std::panic::set_hook(Box::new(|info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string panic payload");
        eprintln!("PANIC: {msg}");
    }));

    match catch_unwind(AssertUnwindSafe(|| dispatch(op, &rest))) {
        Ok(code) => code,
        Err(_) => {
            eprintln!("RESULT panic op={op} exit=3");
            ExitCode::from(3)
        }
    }
}

fn dispatch(op: &str, args: &[String]) -> ExitCode {
    match op {
        "--list" => {
            println!(
                "config-parse config-load config-migrate kb-parse kb-sequence kb-registry \
                 mcp-serve mcp-cmdfile mcp-frame update-manifest update-status update-verify \
                 update-extract font-load font-shape shader-transpile script-scan script-event \
                 ssh-config ssh-known-hosts tmux-parse tmux-layout mux mux-spawn"
            );
            ExitCode::SUCCESS
        }
        "config-parse" => op_config_parse(args),
        "config-load" => op_config_load(),
        "config-migrate" => op_config_migrate(),
        "kb-parse" => op_kb_lines(args, "kb-parse", &kb_combo_bytes),
        "kb-sequence" => op_kb_lines(args, "kb-sequence", &kb_sequence_bytes),
        "kb-registry" => op_kb_registry(args),
        "mcp-serve" => {
            par_term_mcp::run_mcp_server();
            finish(true, "op=mcp-serve stdin-closed")
        }
        "mcp-cmdfile" => op_mcp_cmdfile(args),
        "mcp-frame" => op_mcp_frame(args),
        "update-manifest" => op_update_manifest(args),
        "update-status" => op_update_status(args),
        "update-verify" => op_update_verify(args),
        "update-extract" => op_update_extract(args),
        "font-load" => op_font_load(args),
        "font-shape" => op_font_shape(args),
        "shader-transpile" => op_shader_transpile(args),
        "script-scan" => op_script_scan(args),
        "script-event" => op_script_event(args),
        "ssh-config" => op_ssh_hosts(args, "ssh-config"),
        "ssh-known-hosts" => op_ssh_hosts(args, "ssh-known-hosts"),
        "tmux-parse" => op_tmux_parse(args),
        "tmux-layout" => op_tmux_layout(args),
        #[cfg(feature = "mux")]
        "mux" | "mux-spawn" => op_mux(args, op == "mux-spawn"),
        _ => {
            eprintln!("RESULT ok=false error=usage unknown-op={op}");
            ExitCode::from(2)
        }
    }
}

// ---- shared helpers ----

/// Exit 2 (usage) unless argument `idx` is present.
fn arg_or_usage<'a>(args: &'a [String], idx: usize, what: &str) -> Result<&'a str, ExitCode> {
    args.get(idx).map(String::as_str).ok_or_else(|| {
        eprintln!("RESULT ok=false error=usage missing={what} arg-index={idx}");
        ExitCode::from(2)
    })
}

fn read_lossy(args: &[String], idx: usize, what: &str) -> Result<String, ExitCode> {
    let path = arg_or_usage(args, idx, what)?;
    match std::fs::read(path) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Err(e) => {
            eprintln!("RESULT ok=false error=read path={path} {e}");
            Err(ExitCode::from(1))
        }
    }
}

fn read_bin(args: &[String], idx: usize, what: &str) -> Result<Vec<u8>, ExitCode> {
    let path = arg_or_usage(args, idx, what)?;
    match std::fs::read(path) {
        Ok(bytes) => Ok(bytes),
        Err(e) => {
            eprintln!("RESULT ok=false error=read path={path} {e}");
            Err(ExitCode::from(1))
        }
    }
}

fn finish(ok: bool, detail: &str) -> ExitCode {
    println!("RESULT ok={ok} {detail}");
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

// ---- config / migration ----

fn op_config_parse(args: &[String]) -> ExitCode {
    let text = match read_lossy(args, 0, "config-file") {
        Ok(t) => t,
        Err(code) => return code,
    };
    match par_term_config::yaml::from_str::<par_term_config::Config>(&text) {
        Ok(_) => finish(true, "op=config-parse parsed"),
        Err(e) => finish(false, &format!("op=config-parse error={e}")),
    }
}

fn op_config_load() -> ExitCode {
    match par_term_config::Config::load() {
        Ok(_) => finish(true, "op=config-load loaded"),
        Err(e) => finish(false, &format!("op=config-load error={e}")),
    }
}

fn op_config_migrate() -> ExitCode {
    par_term_integrations::config_migration::migrate_legacy_config_dir();
    finish(true, "op=config-migrate done")
}

// ---- keybindings ----

fn kb_combo_bytes(line: &str) -> Result<Vec<u8>, String> {
    let combo = par_term_keybindings::parser::parse_key_combo(line).map_err(|e| e.to_string())?;
    par_term_keybindings::parser::key_combo_to_bytes(&combo)
}

fn kb_sequence_bytes(line: &str) -> Result<Vec<u8>, String> {
    par_term_keybindings::parser::parse_key_sequence(line).map(|seqs| seqs.concat())
}

fn op_kb_lines(
    args: &[String],
    op: &str,
    line_fn: &dyn Fn(&str) -> Result<Vec<u8>, String>,
) -> ExitCode {
    let text = match read_lossy(args, 0, "keys-file") {
        Ok(t) => t,
        Err(code) => return code,
    };
    let mut ok = 0usize;
    let mut bad = 0usize;
    for line in text.lines() {
        match line_fn(line) {
            Ok(_) => ok += 1,
            Err(e) => {
                bad += 1;
                println!("KB-ERR line={line:?} error={e}");
            }
        }
    }
    finish(bad == 0 || ok > 0, &format!("op={op} ok={ok} bad={bad}"))
}

fn op_kb_registry(args: &[String]) -> ExitCode {
    let text = match read_lossy(args, 0, "bindings-file") {
        Ok(t) => t,
        Err(code) => return code,
    };
    let binds: Vec<par_term_config::KeyBinding> = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => return finish(false, &format!("op=kb-registry parse error={e}")),
    };
    let registry = par_term_keybindings::KeybindingRegistry::from_config(&binds);
    finish(
        true,
        &format!(
            "op=kb-registry loaded={} registry={}",
            binds.len(),
            registry.len()
        ),
    )
}

// ---- mcp ----

fn op_mcp_cmdfile(args: &[String]) -> ExitCode {
    let path = match arg_or_usage(args, 0, "command-file") {
        Ok(p) => p.to_owned(),
        Err(code) => return code,
    };
    let p = Path::new(&path);
    let file = match par_term_config::agent_commands::load_command_file(p) {
        Ok(f) => f,
        Err(e) => return finish(false, &format!("op=mcp-cmdfile load error={e}")),
    };
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    match par_term_config::agent_commands::validate_command(&file, &stem) {
        Ok(()) => finish(true, &format!("op=mcp-cmdfile stem={stem} validated")),
        Err(e) => finish(
            false,
            &format!("op=mcp-cmdfile stem={stem} validate error={e}"),
        ),
    }
}

fn op_mcp_frame(args: &[String]) -> ExitCode {
    let text = match read_lossy(args, 0, "frames-file") {
        Ok(t) => t,
        Err(code) => return code,
    };
    let mut ok = 0usize;
    let mut bad = 0usize;
    for line in text.lines() {
        match serde_json::from_str::<par_term_mcp::jsonrpc::IncomingMessage>(line) {
            Ok(m) => {
                ok += 1;
                println!("MCP-OK method={:?} id_present={}", m.method, m.id.is_some());
            }
            Err(e) => {
                bad += 1;
                println!("MCP-BAD error={e}");
            }
        }
    }
    finish(
        bad == 0 || ok > 0,
        &format!("op=mcp-frame ok={ok} bad={bad}"),
    )
}

// ---- update ----

fn op_update_manifest(args: &[String]) -> ExitCode {
    let dir = match arg_or_usage(args, 0, "manifest-dir") {
        Ok(d) => d,
        Err(code) => return code,
    };
    match par_term_update::manifest::Manifest::load(Path::new(dir)) {
        Ok(m) => finish(true, &format!("op=update-manifest files={}", m.files.len())),
        Err(e) => finish(false, &format!("op=update-manifest error={e}")),
    }
}

fn op_update_status(args: &[String]) -> ExitCode {
    let dir = match arg_or_usage(args, 0, "manifest-dir") {
        Ok(d) => d,
        Err(code) => return code,
    };
    let rel = match arg_or_usage(args, 1, "relative-path") {
        Ok(r) => r,
        Err(code) => return code,
    };
    let manifest = match par_term_update::manifest::Manifest::load(Path::new(dir)) {
        Ok(m) => m,
        Err(e) => return finish(false, &format!("op=update-status error={e}")),
    };
    let status =
        par_term_update::manifest::check_file_status(&Path::new(dir).join(rel), rel, &manifest);
    println!("UPDATE-STATUS rel={rel} status={status:?}");
    finish(true, "op=update-status status-informational")
}

fn op_update_verify(args: &[String]) -> ExitCode {
    let data = match read_bin(args, 0, "data-file") {
        Ok(d) => d,
        Err(code) => return code,
    };
    let sig = match read_lossy(args, 1, "signature-file") {
        Ok(s) => s,
        Err(code) => return code,
    };
    match par_term_update::signature::verify_detached(&data, &sig) {
        Ok(()) => finish(true, "op=update-verify verified"),
        Err(e) => finish(false, &format!("op=update-verify error={e}")),
    }
}

fn op_update_extract(args: &[String]) -> ExitCode {
    let staged = match arg_or_usage(args, 0, "staged-dir") {
        Ok(d) => d,
        Err(code) => return code,
    };
    let zip = match read_bin(args, 1, "zip-file") {
        Ok(z) => z,
        Err(code) => return code,
    };
    match par_term_update::install_methods::extract_bundle(Path::new(staged), &zip) {
        Ok(()) => finish(true, "op=update-extract extracted"),
        Err(e) => finish(false, &format!("op=update-extract error={e}")),
    }
}

// ---- fonts ----

fn op_font_load(args: &[String]) -> ExitCode {
    let bytes = match read_bin(args, 0, "font-file") {
        Ok(b) => b,
        Err(code) => return code,
    };
    match par_term_fonts::FontData::new(bytes) {
        Some(_) => finish(true, "op=font-load loaded"),
        None => finish(false, "op=font-load error=FontData-returned-None"),
    }
}

fn op_font_shape(args: &[String]) -> ExitCode {
    let bytes = match read_bin(args, 0, "font-file") {
        Ok(b) => b,
        Err(code) => return code,
    };
    let text = match arg_or_usage(args, 1, "text") {
        Ok(t) => t,
        Err(code) => return code,
    };
    if par_term_fonts::FontData::new(bytes.clone()).is_none() {
        return finish(false, "op=font-shape error=FontData-returned-None");
    }
    let shared: par_term_fonts::font_manager::SharedFontBytes = std::sync::Arc::new(bytes);
    let mut shaper = par_term_fonts::TextShaper::new();
    let run = shaper.shape_text(
        text,
        shared,
        0,
        0,
        par_term_fonts::ShapingOptions::default(),
    );
    println!(
        "FONT-SHAPE glyphs={} total_advance={}",
        run.glyphs.len(),
        run.total_advance
    );
    finish(true, &format!("op=font-shape glyphs={}", run.glyphs.len()))
}

// ---- shaders ----

fn op_shader_transpile(args: &[String]) -> ExitCode {
    let src = match read_lossy(args, 0, "shader-file") {
        Ok(s) => s,
        Err(code) => return code,
    };
    match par_term_render::custom_shader_renderer::transpiler::transpile_glsl_to_wgsl_source(
        &src, "adv.glsl",
    ) {
        Ok(wgsl) => finish(
            true,
            &format!("op=shader-transpile wgsl-bytes={}", wgsl.len()),
        ),
        Err(e) => finish(false, &format!("op=shader-transpile error={e}")),
    }
}

// ---- scripting ----

fn op_script_scan(args: &[String]) -> ExitCode {
    let dir = match arg_or_usage(args, 0, "plugins-dir") {
        Ok(d) => d,
        Err(code) => return code,
    };
    let (plugins, warnings) = par_term_scripting::manifest::discover_plugins(Path::new(dir));
    finish(
        true,
        &format!(
            "op=script-scan plugins={} warnings={}",
            plugins.len(),
            warnings.len()
        ),
    )
}

fn op_script_event(args: &[String]) -> ExitCode {
    let text = match read_lossy(args, 0, "events-file") {
        Ok(t) => t,
        Err(code) => return code,
    };
    let mut ok = 0usize;
    let mut bad = 0usize;
    for line in text.lines() {
        match serde_json::from_str::<par_term_scripting::protocol::ScriptEvent>(line) {
            Ok(ev) => {
                ok += 1;
                println!("SEVENT-OK kind={:?}", ev.kind);
            }
            Err(e) => {
                bad += 1;
                println!("SEVENT-BAD error={e}");
            }
        }
    }
    finish(
        bad == 0 || ok > 0,
        &format!("op=script-event ok={ok} bad={bad}"),
    )
}

// ---- ssh ----

fn op_ssh_hosts(args: &[String], op: &str) -> ExitCode {
    let text = match read_lossy(args, 0, "ssh-file") {
        Ok(t) => t,
        Err(code) => return code,
    };
    let hosts = if op == "ssh-config" {
        par_term_ssh::config_parser::parse_ssh_config_str(&text)
    } else {
        par_term_ssh::known_hosts::parse_known_hosts_str(&text)
    };
    finish(true, &format!("op={op} hosts={}", hosts.len()))
}

// ---- tmux ----

fn op_tmux_parse(args: &[String]) -> ExitCode {
    let bytes = match read_bin(args, 0, "wire-file") {
        Ok(b) => b,
        Err(code) => return code,
    };
    let mut parser = par_term_emu_core_rust::tmux_control::TmuxControlParser::new(true);
    let raw = parser.parse(&bytes);
    let raw_count = raw.len();
    let converted = par_term_tmux::ParserBridge::convert_all(raw);
    println!("TMUX raw={raw_count} converted={}", converted.len());
    finish(
        true,
        &format!(
            "op=tmux-parse raw={raw_count} converted={}",
            converted.len()
        ),
    )
}

fn op_tmux_layout(args: &[String]) -> ExitCode {
    let text = match read_lossy(args, 0, "layout-file") {
        Ok(t) => t,
        Err(code) => return code,
    };
    let line = text.lines().next().unwrap_or("").trim();
    match par_term_tmux::TmuxLayout::parse(line) {
        Some(layout) => finish(true, &format!("op=tmux-layout parsed={layout:?}")),
        None => finish(false, "op=tmux-layout error=parse-returned-None"),
    }
}

// ---- par-mux client (feature "mux") ----

#[cfg(feature = "mux")]
fn op_mux(args: &[String], spawn: bool) -> ExitCode {
    let op = if spawn { "mux-spawn" } else { "mux" };
    let target = match arg_or_usage(args, 0, if spawn { "name" } else { "socket-path" }) {
        Ok(t) => t,
        Err(code) => return code,
    };
    if args.len() < 2 {
        eprintln!("RESULT ok=false error=usage missing=command");
        return ExitCode::from(2);
    }
    let command = args[1..].join(" ");
    let connect_result = if spawn {
        par_term_mux::MuxSessionClient::connect_or_spawn(target)
    } else {
        par_term_mux::MuxSessionClient::connect(Path::new(target))
    };
    let mut client = match connect_result {
        Ok(c) => c,
        Err(e) => return finish(false, &format!("op={op} connect error={e}")),
    };
    match client.send(&command) {
        Ok(lines) => {
            for line in &lines {
                println!("MUX-LINE {line}");
            }
            finish(true, &format!("op={op} lines={}", lines.len()))
        }
        Err(e) => finish(false, &format!("op={op} send error={e}")),
    }
}
