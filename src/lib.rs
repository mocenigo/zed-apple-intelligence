use zed_extension_api::{self as zed, settings::LspSettings, LanguageServerId, Result, Worktree};

const SERVER: &str = "apple-intelligence-lsp";

struct AppleIntelligence;

impl zed::Extension for AppleIntelligence {
    fn new() -> Self {
        AppleIntelligence
    }

    fn language_server_command(
        &mut self,
        id: &LanguageServerId,
        worktree: &Worktree,
    ) -> Result<zed::Command> {
        if zed::current_platform().0 != zed::Os::Mac {
            return Err("Apple Intelligence is only available on macOS".into());
        }
        let binary = LspSettings::for_worktree(id.as_ref(), worktree)
            .ok()
            .and_then(|s| s.binary);
        let args = binary.as_ref().and_then(|b| b.arguments.clone()).unwrap_or_default();
        // Lookup order: `lsp.apple-intelligence.binary.path` setting, PATH, extension work dir.
        let command = binary
            .and_then(|b| b.path)
            .or_else(|| worktree.which(SERVER))
            .or_else(|| {
                std::fs::metadata(SERVER).ok().filter(|m| m.is_file())?;
                Some(std::env::current_dir().ok()?.join(SERVER).to_string_lossy().into_owned())
            })
            .ok_or_else(|| {
                format!("`{SERVER}` not found: build it from the extension's `server` directory and put it on PATH")
            })?;
        Ok(zed::Command { command, args, env: vec![] })
    }
}

zed::register_extension!(AppleIntelligence);
