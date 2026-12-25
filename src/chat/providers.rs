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

const ZAI_NOTES: (&str, &str) = (
    "Call the web search of the Z.ai Coding Plan: MCP server zai-search, tool web_search_prime with the argument search_query",
    r#"Call the tool in Lua. Replace the query:
local r = walnut.mcp('zai-search', 'web_search_prime', { search_query = 'SQLite window functions', location = 'us' })
local v = r.content[1].text
for _ = 1, 3 do
  if type(v) == 'string' then
    local ok, decoded = pcall(walnut.json_decode, v)
    if ok then v = decoded end
  end
end
local out = {}
for i, hit in ipairs(type(v) == 'table' and v or {}) do
  out[i] = { title = hit.title, link = hit.link, content = type(hit.content) == 'string' and hit.content:sub(1, 500) or hit.content }
end
return #out > 0 and out or v
location selects the region of the search. Z.ai uses cn when you omit it. Use us when the user is outside China.
The result is an array with title, link and content for each page, or lines with Title: and URL:.
The list keeps the first 500 characters of each page. Walnut cuts a longer result.
A result that starts with MCP error -429 means that the plan has no search credits. Tell the user and stop.
One search costs 1.2 credits of the plan, so write a specific query.
This server has no fetch tool and no resources. Fetch each page that you cite with one Python step with only this line. Replace the example URL with a link of the list:
request("fetch_source", {"url": "https://sqlite.org/windowfunctions.html"})
Check each claim against the text of the page."#,
);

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
        } else if let Some(server) = value.strip_prefix("mcp:") {
            let policy: Option<String> = self
                .db
                .scalar("SELECT policy FROM _mcp_servers WHERE name=?", [server])?;
            format!(
                "{title} · MCP {server} · {}",
                policy.unwrap_or_else(|| "removed".into())
            )
        } else if provider::usable(&self.db, &value) {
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
        let servers: Vec<(String, String)> = if role == "search_model" {
            crate::mcp::search_servers(&self.db)?
        } else {
            Vec::new()
        };
        if role == "search_model"
            && names.iter().any(|n| n == "zai")
            && !servers.iter().any(|(s, _)| s == ZAI_SEARCH.0)
        {
            options.push((":zai", "Z.ai Coding Plan search"));
        }
        options.extend(servers.iter().map(|(v, l)| (v.as_str(), l.as_str())));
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
        if source == ":zai" || servers.iter().any(|(s, _)| s == source) {
            say(MUTED, "  Connecting to the search server…");
            let found = if source == ":zai" {
                self.zai_search()
            } else {
                Ok(source.to_string())
            };
            match found.and_then(|server| {
                crate::mcp::attach_search(&mut self.db, &self.session, &server)?;
                Ok(server)
            }) {
                Ok(server) => self.set(role, &format!("mcp:{server}"))?,
                Err(e) => {
                    say(
                        GOLD,
                        &format!("  Search not available. Nothing changed · {e}"),
                    );
                    return Ok(());
                }
            }
            say(GREEN, &format!("  {}", self.role_label(role)?));
            return Ok(());
        }
        if source == ":none" {
            if role == "luna" {
                self.set_decisions(false)?;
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
                self.set_decisions(true)?;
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
        self.db.execute(
            "INSERT OR IGNORE INTO skills VALUES(?1,?2,?3)",
            params![name, ZAI_NOTES.0, ZAI_NOTES.1],
        )?;
        Ok(name.to_string())
    }

    fn set(&self, key: &str, value: &str) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO _config VALUES (?,?)",
            params![key, value],
        )?;
        Ok(())
    }

    fn set_decisions(&mut self, on: bool) -> Result<()> {
        let tx = self.db.immediate()?;
        for key in DECISIONS {
            tx.execute("DELETE FROM _config WHERE k=?", [key])?;
            if !on {
                tx.execute("INSERT INTO _config VALUES (?,'0')", [key])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}
