use super::{Chat, ask, choose, listed};
use crate::provider::{self, Endpoint};
use crate::store::Query;
use crate::terminal::{self, GOLD, GREEN, MUTED, say};
use crate::{Result, model};
use rusqlite::params;

const PRESETS: &[(&str, &str, &str)] = &[
    ("zai", "Z.ai", "https://api.z.ai/api/v1"),
    ("openai", "OpenAI", "https://api.openai.com/v1"),
    ("openrouter", "OpenRouter", "https://openrouter.ai/api/v1"),
    (
        "ollama",
        "Ollama on this computer",
        "http://localhost:11434/v1",
    ),
];

const ROLES: &[(&str, &str)] = &[
    ("model", "Main model"),
    ("luna", "Decisions"),
    ("search_model", "Web search"),
    ("team_model", "Workers"),
];

const ZAI_SEARCH: (&str, &str) = ("zai-search", "/api/mcp/web_search_prime/mcp");

const DECISIONS: &[&str] = &["route", "direct", "luna_review"];

fn role_title(role: &str) -> &'static str {
    ROLES
        .iter()
        .find(|(key, _)| *key == role)
        .map_or("Model", |(_, title)| title)
}

fn read_key(prompt: &str) -> Result<Option<String>> {
    loop {
        let Some(key) = terminal::secret(&format!("  {prompt} > "))? else {
            return Ok(None);
        };
        if key.is_empty() {
            return Ok(Some(key));
        }
        match terminal::secret("  Paste the key again > ")? {
            None => return Ok(None),
            Some(again) if again == key => return Ok(Some(key)),
            Some(_) => say(GOLD, "  The keys do not match. Try again."),
        }
    }
}

impl Chat<'_> {
    fn decisions(&self) -> Result<bool> {
        for key in DECISIONS {
            if self.cfg(key)? != "0" {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn ready(&self) -> Result<bool> {
        Ok(provider::usable(&self.db, &self.cfg("model")?))
    }

    fn role_label(&self, role: &str) -> Result<String> {
        let title = role_title(role);
        let value = self.cfg(role)?;
        Ok(if role == "luna" && !self.decisions()? {
            format!("{title} · off")
        } else if value.is_empty() {
            format!("{title} · same as main model")
        } else if value.starts_with("mcp:") || provider::usable(&self.db, &value) {
            format!("{title} · {value}")
        } else {
            format!("{title} · {value} · no key")
        })
    }

    pub fn providers(&mut self) -> Result<()> {
        let mut marked = if self.ready()? { "" } else { ":add" }.to_string();
        loop {
            let mut items = Vec::new();
            for (role, _) in ROLES {
                items.push((format!(":{role}"), self.role_label(role)?));
            }
            for (name, url, keyed) in self.db.tuples::<(String, String, bool)>(
                "SELECT name,url,secret IS NOT NULL FROM _providers ORDER BY name",
                [],
            )? {
                let state = match provider::named(&self.db, &name) {
                    Err(_) => "key missing",
                    Ok(_) if keyed => "key saved",
                    Ok(_) => "no key",
                };
                let host = provider::host(&url)?;
                items.push((name.clone(), format!("Provider {name} · {host} · {state}")));
            }
            items.push((":add".into(), "Add a provider…".into()));
            items.push((":done".into(), "Done".into()));
            let options: Vec<(&str, &str)> = items
                .iter()
                .map(|(key, label)| (key.as_str(), label.as_str()))
                .collect();
            let Some(choice) = choose("Providers and models", &options, &marked)? else {
                return Ok(());
            };
            marked = choice.to_string();
            match choice {
                ":done" => return Ok(()),
                ":add" => self.add_provider()?,
                _ => match choice.strip_prefix(':') {
                    Some(role) => self.choose_role(role)?,
                    None => self.edit_provider(choice)?,
                },
            }
        }
    }

    fn add_provider(&mut self) -> Result<()> {
        let known = provider::names(&self.db)?;
        let mut options: Vec<(&str, &str)> = PRESETS
            .iter()
            .filter(|(name, _, _)| !known.iter().any(|k| k == name))
            .map(|&(name, label, _)| (name, label))
            .collect();
        options.push((":custom", "Other · enter an address"));
        let Some(choice) = choose("Add a provider", &options, "")? else {
            return Ok(());
        };
        let preset = PRESETS.iter().find(|(name, _, _)| *name == choice);
        let (name, url) = match preset {
            Some((name, _, url)) => (name.to_string(), url.to_string()),
            None => {
                say(MUTED, "  The provider must have the OpenAI Responses API.");
                let Some(name) = ask("  Short name, for example local > ")? else {
                    return Ok(());
                };
                let Some(url) = ask("  Base address, for example https://host/v1 > ")? else {
                    return Ok(());
                };
                (name.trim().to_string(), url.trim().to_string())
            }
        };
        if known.contains(&name) {
            say(GOLD, &format!("  {name} exists. Choose it in the list."));
            return Ok(());
        }
        if let Err(e) = provider::check(&name, &url, false) {
            say(GOLD, &format!("  {e}"));
            return Ok(());
        }
        let key = if name == "ollama" {
            String::new()
        } else {
            let prompt = if preset.is_some() {
                format!("API key for {name} (hidden)")
            } else {
                "API key (hidden, empty for none)".into()
            };
            let Some(key) = read_key(&prompt)? else {
                return Ok(());
            };
            if key.is_empty() && preset.is_some() {
                say(GOLD, "  No key entered.");
                return Ok(());
            }
            key
        };
        if !self.store_provider(&name, &url, &key)? {
            return Ok(());
        }
        for role in ["model", "luna"] {
            let needed = role == "model" || self.decisions()?;
            if needed && !provider::usable(&self.db, &self.cfg(role)?) {
                self.choose_role(role)?;
            }
        }
        Ok(())
    }

    fn store_provider(&mut self, name: &str, url: &str, key: &str) -> Result<bool> {
        let key = Some(key).filter(|k| !k.is_empty());
        if let Err(e) = provider::check(name, url, key.is_some()) {
            say(GOLD, &format!("  {e}"));
            return Ok(false);
        }
        say(MUTED, "  Checking the connection…");
        let endpoint = Endpoint::new(name, url, key.map(String::from));
        match model::models(&endpoint) {
            Ok(models) => say(GREEN, &format!("  Connected · {} models", models.len())),
            Err(e) => {
                say(GOLD, &format!("  Check failed · {e}"));
                let options = [("discard", "Do not save"), ("save", "Save anyway")];
                if choose("The model list did not load", &options, "")? != Some("save") {
                    return Ok(false);
                }
            }
        }
        provider::save(&mut self.db, name, url, key)?;
        say(GREEN, &format!("  Saved {name}"));
        Ok(true)
    }

    fn edit_provider(&mut self, name: &str) -> Result<()> {
        let options = [
            ("test", "Check the connection"),
            ("key", "Replace the key"),
            ("remove", "Remove the provider and its key"),
        ];
        match choose(name, &options, "")? {
            Some("test") => {
                say(MUTED, "  Checking the connection…");
                match listed(&self.db, name) {
                    Ok(models) => say(GREEN, &format!("  Connected · {} models", models.len())),
                    Err(e) => say(GOLD, &format!("  Check failed · {e}")),
                }
            }
            Some("key") => {
                let url: String = self
                    .db
                    .scalar("SELECT url FROM _providers WHERE name=?", [name])?;
                match read_key(&format!("API key for {name} (hidden)"))? {
                    Some(key) if !key.is_empty() => {
                        self.store_provider(name, &url, &key)?;
                    }
                    _ => say(MUTED, "  Key not changed."),
                }
            }
            Some("remove") => match provider::remove(&mut self.db, name, true) {
                Ok(()) => say(GREEN, &format!("  Removed {name}")),
                Err(e) => say(GOLD, &format!("  {e}")),
            },
            _ => (),
        }
        Ok(())
    }

    fn choose_role(&mut self, role: &str) -> Result<()> {
        let title = role_title(role);
        let extra = match role {
            "model" => None,
            "luna" => Some((":none", "Off · no decisions or draft reviews")),
            _ => Some((":none", "Same as main model")),
        };
        let names = provider::names(&self.db)?;
        let mut options: Vec<(&str, &str)> = extra.into_iter().collect();
        if Endpoint::default().address("").is_ok() {
            options.push(("", "Default · OPENAI_API_KEY"));
        }
        let tools: Vec<(String, String)> = if role == "search_model" {
            crate::mcp::search_tools(&self.db, None)?
                .into_iter()
                .map(|tool| (format!("mcp:{tool}"), format!("MCP {tool}")))
                .collect()
        } else {
            Vec::new()
        };
        if role == "search_model"
            && names.iter().any(|n| n == "zai")
            && !tools
                .iter()
                .any(|(_, l)| l.starts_with(&format!("MCP {}/", ZAI_SEARCH.0)))
        {
            options.push((":zai", "Z.ai Coding Plan search"));
        }
        options.extend(tools.iter().map(|(v, l)| (v.as_str(), l.as_str())));
        options.extend(names.iter().map(|n| (n.as_str(), n.as_str())));
        if options.len() == usize::from(extra.is_some()) {
            return self.add_provider();
        }
        let current = self.cfg(role)?;
        let (endpoint, _) = provider::resolve(&self.db, &current).unwrap_or_default();
        let source = if options.len() == 1 {
            options[0].0
        } else {
            let Some(source) =
                choose(&format!("{title} · provider"), &options, &endpoint.provider)?
            else {
                return Ok(());
            };
            source
        };
        if source == ":zai" || source.starts_with("mcp:") {
            let target = if source == ":zai" {
                say(MUTED, "  Connecting to the search server…");
                match self.zai_search() {
                    Ok(tool) => format!("mcp:{tool}"),
                    Err(e) => {
                        say(
                            GOLD,
                            &format!("  Search not available. Nothing changed · {e}"),
                        );
                        return Ok(());
                    }
                }
            } else {
                source.to_string()
            };
            let args = if target.starts_with(&format!("mcp:{}/", ZAI_SEARCH.0)) {
                r#"{"location":"us"}"#
            } else {
                ""
            };
            self.set("search_args", args)?;
            self.set(role, &target)?;
            say(GREEN, &format!("  {}", self.role_label(role)?));
            return Ok(());
        }
        if source == ":none" {
            if role == "luna" {
                self.set_decisions("0")?;
            } else {
                self.set(role, "")?;
            }
            say(GREEN, &format!("  {}", self.role_label(role)?));
            return Ok(());
        }
        say(MUTED, "  Loading models…");
        let models = listed(&self.db, source).unwrap_or_else(|e| {
            say(GOLD, &format!("  No model list · {e}"));
            Vec::new()
        });
        let mut options: Vec<(&str, &str)> =
            models.iter().map(|m| (m.as_str(), m.as_str())).collect();
        options.push((":type", "Enter a model name…"));
        let picked = match choose(title, &options, &current)? {
            None => return Ok(()),
            Some(":type") => match ask("  Model name > ")? {
                Some(name) if !name.trim().is_empty() => provider::qualify(source, name.trim()),
                _ => return Ok(()),
            },
            Some(name) => name.to_string(),
        };
        if role == "luna" {
            say(MUTED, "  Checking decisions with one small request…");
            if let Err(e) = crate::decisions::probe(&self.db, &picked) {
                say(
                    GOLD,
                    &format!("  {picked} cannot make decisions. Nothing changed · {e}"),
                );
                return Ok(());
            }
            self.set(role, &picked)?;
            if !self.decisions()? {
                self.set_decisions("1")?;
            }
        } else {
            self.set(role, &picked)?;
        }
        say(GREEN, &format!("  {}", self.role_label(role)?));
        Ok(())
    }

    fn zai_search(&mut self) -> Result<String> {
        let (name, path) = ZAI_SEARCH;
        let (url, secret): (String, Option<String>) = self
            .db
            .tuple("SELECT url,secret FROM _providers WHERE name='zai'", [])?;
        let secret = secret.ok_or("the provider zai has no key")?;
        let headers: String = self.db.scalar(
            "SELECT json_object('Authorization','Bearer {{secret:'||?||'}}')",
            [secret],
        )?;
        let url = format!("{}{path}", crate::mcp::origin_of(&url)?);
        crate::mcp::register(&mut self.db, name, &url, &headers)?;
        crate::mcp::search_tools(&self.db, Some(name))?
            .into_iter()
            .next()
            .ok_or_else(|| "the server has no search tool".into())
    }

    fn set(&self, key: &str, value: &str) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO _config VALUES (?,?)",
            params![key, value],
        )?;
        Ok(())
    }

    fn set_decisions(&mut self, value: &str) -> Result<()> {
        let tx = self.db.immediate()?;
        for key in DECISIONS {
            tx.execute(
                "INSERT OR REPLACE INTO _config VALUES (?,?)",
                params![key, value],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
