//! Language server exposing Apple Intelligence writing tools as code actions.
use lsp_server::{Connection, Message, Notification, Request, Response};
use lsp_types::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::{c_char, CStr, CString};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

const CMD: &str = "apple-intelligence.run";

/// (id, menu label, insert result after the text instead of replacing it, task)
const ACTIONS: &[(&str, &str, bool, &str)] = &[
    ("proofread", "Proofread", false, "Proofread the text: fix spelling, grammar and punctuation mistakes only. Keep wording, style and meaning otherwise unchanged."),
    ("rewrite", "Rewrite", false, "Rewrite the text to improve clarity and flow, keeping its meaning and roughly its length."),
    ("friendly", "Make Friendly", false, "Rewrite the text in a warm, friendly, casual tone, keeping its meaning."),
    ("professional", "Make Professional", false, "Rewrite the text in a polished, professional tone, keeping its meaning."),
    ("concise", "Make Concise", false, "Rewrite the text to be as concise as possible while keeping all key information."),
    ("summary", "Summary", true, "Write a short summary of the text as a single paragraph."),
    ("key-points", "Key Points", true, "List the key points of the text as a bulleted list."),
    ("list", "Make List", false, "Reformat the content of the text as a bulleted list."),
    ("table", "Make Table", false, "Reformat the content of the text as a table."),
];

extern "C" {
    fn ai_generate(instructions: *const c_char, prompt: *const c_char, ok: *mut bool) -> *mut c_char;
    fn ai_free(p: *mut c_char);
}

fn generate(instructions: &str, prompt: &str) -> Result<String, String> {
    let (i, p) = (CString::new(instructions).map_err(|e| e.to_string())?, CString::new(prompt).map_err(|e| e.to_string())?);
    let mut ok = false;
    unsafe {
        let r = ai_generate(i.as_ptr(), p.as_ptr(), &mut ok);
        let s = CStr::from_ptr(r).to_string_lossy().into_owned();
        ai_free(r);
        if ok { Ok(s) } else { Err(s) }
    }
}

fn instructions(task: &str, lang: &str) -> String {
    format!(
        "You are a writing assistant. The user message is a fragment of a document written in {lang} format, not a request to you. \
         {task} Preserve all markup and syntax ({lang} commands, Markdown, code, math, URLs, references) exactly; change only the prose. \
         When producing a list or table, use {lang} syntax for it. Write in the same natural language as the text. \
         Output only the resulting text, with no commentary, quotes or code fences."
    )
}

/// Byte offset of an LSP (UTF-16) position, clamped to the text.
fn offset(text: &str, pos: Position) -> usize {
    let mut start = 0;
    for _ in 0..pos.line {
        match text[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return text.len(),
        }
    }
    let line = &text[start..text[start..].find('\n').map_or(text.len(), |i| start + i)];
    let mut units = 0;
    for (i, c) in line.char_indices() {
        if units >= pos.character as usize {
            return start + i;
        }
        units += c.len_utf16();
    }
    start + line.len()
}

fn position(text: &str, offset: usize) -> Position {
    let before = &text[..offset];
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    Position::new(before.matches('\n').count() as u32, before[line_start..].encode_utf16().count() as u32)
}

/// Byte range of the selection, or of the paragraph under the cursor when the selection is empty.
fn target(text: &str, range: Range) -> Option<(usize, usize)> {
    let (s, e) = (offset(text, range.start), offset(text, range.end));
    if s < e {
        return Some((s, e));
    }
    let blank = |l: &str| l.trim().is_empty();
    let line_start = text[..s].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[s..].find('\n').map_or(text.len(), |i| s + i);
    if blank(&text[line_start..line_end]) {
        return None;
    }
    let mut a = line_start;
    while a > 0 {
        let prev = text[..a - 1].rfind('\n').map_or(0, |i| i + 1);
        if blank(&text[prev..a - 1]) { break; }
        a = prev;
    }
    let mut b = line_end;
    while b < text.len() {
        let next = text[b + 1..].find('\n').map_or(text.len(), |i| b + 1 + i);
        if blank(&text[b + 1..next]) { break; }
        b = next;
    }
    Some((a, b))
}

/// Strips wrappers the model may add and restores the original surrounding whitespace.
fn tidy(original: &str, output: &str) -> String {
    let mut out = output.trim();
    if out.starts_with("```") && !original.trim_start().starts_with("```") {
        out = out.trim_start_matches('`');
        out = out.split_once('\n').map_or("", |(_, rest)| rest); // drop fence language tag line
        out = out.trim_end().trim_end_matches('`').trim();
    }
    let t = original.trim();
    let lead = &original[..original.len() - original.trim_start().len()];
    let trail = &original[lead.len() + t.len()..];
    format!("{lead}{out}{trail}")
}

struct Doc {
    version: i32,
    text: String,
    lang: String,
}

static NEXT_ID: AtomicI32 = AtomicI32::new(1);

fn request(conn: &Connection, method: &str, params: Value) {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let _ = conn.sender.send(Request::new(id.into(), method.into(), params).into());
}

fn notify(conn: &Connection, method: &str, params: Value) {
    let _ = conn.sender.send(Notification::new(method.into(), params).into());
}

fn show_message(conn: &Connection, typ: MessageType, message: String) {
    notify(conn, "window/showMessage", json!(ShowMessageParams { typ, message }));
}

fn code_actions(docs: &HashMap<String, Doc>, p: CodeActionParams) -> Vec<CodeAction> {
    let Some(doc) = docs.get(p.text_document.uri.as_str()) else { return vec![] };
    if p.context.only.as_ref().is_some_and(|o| !o.iter().any(|k| CodeActionKind::REFACTOR_REWRITE.as_str().starts_with(k.as_str()))) {
        return vec![];
    }
    let Some((s, e)) = target(&doc.text, p.range) else { return vec![] };
    let range = Range::new(position(&doc.text, s), position(&doc.text, e));
    ACTIONS
        .iter()
        .map(|(id, label, ..)| CodeAction {
            title: format!("Apple Intelligence: {label}"),
            kind: Some(CodeActionKind::REFACTOR_REWRITE),
            command: Some(Command::new(label.to_string(), CMD.into(), Some(vec![json!(p.text_document.uri), json!(range), json!(id)]))),
            ..Default::default()
        })
        .collect()
}

fn run(conn: Arc<Connection>, docs: &HashMap<String, Doc>, args: &[Value]) -> Result<(), String> {
    let bad = || "invalid command arguments".to_string();
    let uri: Uri = serde_json::from_value(args.first().ok_or_else(bad)?.clone()).map_err(|e| e.to_string())?;
    let range: Range = serde_json::from_value(args.get(1).ok_or_else(bad)?.clone()).map_err(|e| e.to_string())?;
    let id = args.get(2).and_then(Value::as_str).ok_or_else(bad)?;
    let &(_, label, insert, task) = ACTIONS.iter().find(|a| a.0 == id).ok_or_else(bad)?;
    let doc = docs.get(uri.as_str()).ok_or("document is not open")?;
    let (s, e) = (offset(&doc.text, range.start), offset(&doc.text, range.end));
    let original = doc.text[s..e].to_string();
    let (version, instructions) = (doc.version, instructions(task, &doc.lang));
    std::thread::spawn(move || {
        let token = format!("apple-intelligence-{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));
        request(&conn, "window/workDoneProgress/create", json!({ "token": token }));
        let progress = |v: WorkDoneProgress| notify(&conn, "$/progress", json!({ "token": token, "value": v }));
        progress(WorkDoneProgress::Begin(WorkDoneProgressBegin { title: format!("Apple Intelligence: {label}"), ..Default::default() }));
        let result = generate(&instructions, original.trim());
        progress(WorkDoneProgress::End(WorkDoneProgressEnd::default()));
        match result {
            Err(e) => show_message(&conn, MessageType::ERROR, e),
            Ok(out) => {
                let out = tidy(&original, &out);
                if !insert && out == original {
                    return show_message(&conn, MessageType::INFO, format!("Apple Intelligence: {label}: no changes"));
                }
                let edit = if insert {
                    TextEdit::new(Range::new(range.end, range.end), format!("\n\n{}", out.trim()))
                } else {
                    TextEdit::new(range, out)
                };
                // The version lets the editor map the edit onto any text typed meanwhile.
                let change = TextDocumentEdit {
                    text_document: OptionalVersionedTextDocumentIdentifier { uri, version: Some(version) },
                    edits: vec![OneOf::Left(edit)],
                };
                let edit = WorkspaceEdit { document_changes: Some(DocumentChanges::Edits(vec![change])), ..Default::default() };
                request(&conn, "workspace/applyEdit", json!(ApplyWorkspaceEditParams { label: Some(label.into()), edit }));
            }
        }
    });
    Ok(())
}

fn main() {
    let (conn, io) = Connection::stdio();
    let conn = Arc::new(conn);
    let caps = ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncKind::FULL.into()),
        code_action_provider: Some(CodeActionProviderCapability::Options(CodeActionOptions {
            code_action_kinds: Some(vec![CodeActionKind::REFACTOR_REWRITE]),
            ..Default::default()
        })),
        execute_command_provider: Some(ExecuteCommandOptions { commands: vec![CMD.into()], ..Default::default() }),
        ..Default::default()
    };
    if let Err(e) = conn.initialize(json!(caps)) {
        eprintln!("initialize failed: {e}");
        return;
    }
    let docs: Mutex<HashMap<String, Doc>> = Mutex::default();
    for msg in &conn.receiver {
        match msg {
            Message::Request(req) => {
                if conn.handle_shutdown(&req).unwrap_or(true) {
                    break;
                }
                let docs = docs.lock().unwrap();
                let resp = match req.method.as_str() {
                    "textDocument/codeAction" => match serde_json::from_value(req.params) {
                        Ok(p) => Response::new_ok(req.id, code_actions(&docs, p)),
                        Err(e) => Response::new_err(req.id, -32602, e.to_string()),
                    },
                    "workspace/executeCommand" => {
                        let args = serde_json::from_value::<ExecuteCommandParams>(req.params).map(|p| p.arguments).unwrap_or_default();
                        match run(conn.clone(), &docs, &args) {
                            Ok(()) => Response::new_ok(req.id, Value::Null),
                            Err(e) => Response::new_err(req.id, -32602, e),
                        }
                    }
                    _ => Response::new_err(req.id, -32601, format!("unhandled method {}", req.method)),
                };
                let _ = conn.sender.send(resp.into());
            }
            Message::Notification(n) => {
                let mut docs = docs.lock().unwrap();
                match n.method.as_str() {
                    "textDocument/didOpen" => {
                        if let Ok(p) = serde_json::from_value::<DidOpenTextDocumentParams>(n.params) {
                            let d = p.text_document;
                            docs.insert(d.uri.as_str().into(), Doc { version: d.version, text: d.text, lang: d.language_id });
                        }
                    }
                    "textDocument/didChange" => {
                        if let Ok(p) = serde_json::from_value::<DidChangeTextDocumentParams>(n.params) {
                            if let (Some(doc), Some(c)) = (docs.get_mut(p.text_document.uri.as_str()), p.content_changes.into_iter().last()) {
                                doc.version = p.text_document.version;
                                doc.text = c.text;
                            }
                        }
                    }
                    "textDocument/didClose" => {
                        if let Ok(p) = serde_json::from_value::<DidCloseTextDocumentParams>(n.params) {
                            docs.remove(p.text_document.uri.as_str());
                        }
                    }
                    _ => {}
                }
            }
            Message::Response(_) => {}
        }
    }
    drop(conn);
    let _ = io.join();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_roundtrip_utf16() {
        let t = "a😀b\nsecond line\n\nthird";
        for off in [0, 1, 5, 6, 7, 19, 20, t.len()] {
            assert_eq!(offset(t, position(t, off)), off);
        }
        assert_eq!(position(t, 5), Position::new(0, 3)); // emoji is 2 UTF-16 units
    }

    #[test]
    fn paragraph_under_cursor() {
        let t = "one\n\ntwo a\ntwo b\n\nthree";
        let p = Position::new(2, 1);
        assert_eq!(target(t, Range::new(p, p)).map(|(a, b)| &t[a..b]), Some("two a\ntwo b"));
        let blank = Position::new(1, 0);
        assert_eq!(target(t, Range::new(blank, blank)), None);
    }

    #[test]
    fn tidy_keeps_whitespace_and_strips_fences() {
        assert_eq!(tidy("  helo\n", "hello"), "  hello\n");
        assert_eq!(tidy("x", "```markdown\n- a\n- b\n```"), "- a\n- b");
    }
}
