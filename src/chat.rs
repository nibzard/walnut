mod attend;
mod providers;
mod recall;
use crate::store::{CHAT_USER, Query};
use crate::terminal::{self, GOLD, GREEN, MUTED, Output, RED, SHADE, paint, rows, say};
use crate::{Result, local, runtime, store};
pub use recall::{keywords, recall};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params, types::Value};
use rustyline::{
    Context, Editor, Helper,
    completion::{Completer, Pair},
    error::ReadlineError,
    history::DefaultHistory,
    validate::{ValidationContext, ValidationResult, Validator},
};
use std::{
    collections::BTreeMap,
    io::{self, IsTerminal},
    path::PathBuf,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

const TASK_HEADERS: &[&str] = &["Task", "State", "Result"];
const EFFECTS: &str = "turn AS Turn,call_id AS Call,seq AS Seq,kind AS Kind,ok AS OK,fuel_used AS Fuel,substr(coalesce(response,''),1,80) AS Output FROM _wasm_effects";

const COMMON: &[(&str, &str)] = &[
    ("/help [all]", "Show common commands or the full list"),
    ("/whatsnew", "See release highlights and examples"),
    ("/attach PATH", "Save a file in the workspace"),
    ("/model", "Choose the workspace model and reasoning effort"),
    (
        "/providers",
        "Add providers and keys, and choose the model of each role",
    ),
    ("/new", "Start a conversation in this workspace"),
    ("/info", "Inspect this workspace"),
    ("/overview", "Review workspace activity and skill runs"),
    ("/fresh", "Back up this workspace and start from defaults"),
    ("/sessions", "Show recent conversations"),
    ("/switch ID", "Open a conversation"),
    ("/resume", "Continue unfinished work"),
    (
        "/permissions [read|ask|yolo]",
        "Show or change local access",
    ),
    ("/undo [TURN]", "Review and undo SQLite changes"),
    ("/usage", "Show session usage"),
    ("/exit", "Leave chat"),
];

const MORE: &[(&str, &str)] = &[
    ("/clock", "Show local time, UTC and Unix time"),
    ("/skills", "Browse saved skills"),
    ("/artifacts", "List saved files"),
    ("/fs [PATH]", "List or read transactional /workspace files"),
    (
        "/wasm [SUBCMD]",
        "Inspect WASM modules, effects, replay, and branches",
    ),
    ("/memory", "Show saved preferences"),
    ("/remember TEXT", "Save a preference"),
    ("/forget ID", "Remove a saved preference"),
    ("/show TURN", "Inspect calls, results and usage"),
    ("/history", "Show recent turns"),
    ("/files [PATH]", "List saved files or inspect a local path"),
    ("/mcp", "Choose MCP servers for this chat"),
    ("/mcp NAME", "Attach or detach one MCP server"),
    ("/task PROMPT", "Queue a background task"),
    ("/watch SECONDS PROMPT", "Repeat a task"),
    ("/routine", "Preview or manage import routines"),
    ("/answer ID TEXT", "Answer a waiting routine"),
    ("/tasks", "Show schedules and recent results"),
    ("/cancel ID", "Stop a schedule"),
    ("/result JOB", "Read a job result"),
    ("/skill NAME", "Read a saved skill"),
    ("/team", "Configure swarm models, workers and isolation"),
    ("/board", "Show the shared team board"),
    ("/agents", "Show agent identities and roles"),
    ("/spawn PROMPT", "Queue a child assignment"),
    ("/assign NAME PROMPT", "Queue work for a registered agent"),
    ("/wait ID", "Process an assignment and show its result"),
    ("/send NAME BODY", "Send an agent a message"),
    ("/messages", "Read workspace messages"),
    ("/tree", "Show tasks and dependencies"),
    ("/budget", "Show shared token and time limits"),
    ("/watch task ID", "Follow a delegated task"),
    ("/cancel task ID", "Stop a task tree"),
    ("/results [ID]", "Read delegated results"),
    ("/events", "Show team events"),
    ("/evidence [ID]", "Inspect shared sources"),
];

type Family = Vec<((u64, u64), String)>;

static NAMES: std::sync::LazyLock<Vec<&str>> = std::sync::LazyLock::new(|| {
    let mut names = Vec::new();
    for &(usage, _) in COMMON.iter().chain(MORE) {
        let name = usage.split(' ').next().unwrap_or(usage);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
});

struct Slash {
    db: Option<Connection>,
}

impl Helper for Slash {}

impl Validator for Slash {
    fn validate(&self, ctx: &mut ValidationContext<'_>) -> rustyline::Result<ValidationResult> {
        let input = ctx.input();
        let open = input.contains("```") && crate::artifact::split(input).open.is_some();
        Ok(if open {
            ValidationResult::Incomplete
        } else {
            ValidationResult::Valid(None)
        })
    }
}

struct SlashHint {
    text: String,
    suffix: Option<String>,
}

impl rustyline::hint::Hint for SlashHint {
    fn display(&self) -> &str {
        &self.text
    }

    fn completion(&self) -> Option<&str> {
        self.suffix.as_deref()
    }
}

impl SlashHint {
    fn from_choices(prefix: &str, choices: &[Pair]) -> Option<Self> {
        let mut labels = choices
            .iter()
            .map(|choice| choice.replacement.as_str())
            .filter(|label| !label.chars().any(char::is_control));
        let first = labels.next()?;
        if choices.len() == 1 {
            let suffix = first.strip_prefix(prefix)?;
            return (!suffix.is_empty()).then(|| Self {
                text: suffix.into(),
                suffix: Some(suffix.into()),
            });
        }
        let visible: Vec<_> = std::iter::once(first).chain(labels).take(5).collect();
        if visible.len() < 2 {
            return None;
        }
        let more = if visible.len() > 4 { " …" } else { "" };
        Some(Self {
            text: format!(
                "  [Tab: {}{more}]",
                visible[..visible.len().min(4)].join(" · ")
            ),
            suffix: None,
        })
    }
}

impl rustyline::hint::Hinter for Slash {
    type Hint = SlashHint;

    fn hint(&self, line: &str, pos: usize, ctx: &Context<'_>) -> Option<SlashHint> {
        if line.contains("```")
            && let Some((name, count)) = &crate::artifact::split(line).open
        {
            return Some(SlashHint {
                text: format!(
                    "  · file block {name} is open · close it with a line of {count} backticks"
                ),
                suffix: None,
            });
        }
        let (start, choices) = self.complete(line, pos, ctx).ok()?;
        SlashHint::from_choices(&line[start..], &choices)
    }
}

impl rustyline::highlight::Highlighter for Slash {
    fn highlight<'l>(&self, line: &'l str, _: usize) -> std::borrow::Cow<'l, str> {
        line.replace('\n', "\n\x1b[K").into()
    }

    fn highlight_prompt<'b, 's: 'b, 'p: 'b>(
        &'s self,
        prompt: &'p str,
        _: bool,
    ) -> std::borrow::Cow<'b, str> {
        if terminal::color() {
            format!("\x1b[0m\x1b[J\x1b[{SHADE}m\x1b[K{prompt}").into()
        } else {
            prompt.into()
        }
    }

    fn highlight_hint<'h>(&self, hint: &'h str) -> std::borrow::Cow<'h, str> {
        paint(&format!("{SHADE};{MUTED}"), hint).into()
    }
}

impl Completer for Slash {
    type Candidate = Pair;

    fn complete(
        &self,
        line: &str,
        pos: usize,
        _: &Context<'_>,
    ) -> rustyline::Result<(usize, Vec<Pair>)> {
        if !line.starts_with('/') || pos != line.len() {
            return Ok((0, Vec::new()));
        }
        let Some((command, prefix)) = line.split_once(' ') else {
            return Ok((
                0,
                NAMES
                    .iter()
                    .copied()
                    .filter(|name| name.starts_with(line))
                    .map(|name| Pair {
                        display: name.into(),
                        replacement: name.into(),
                    })
                    .collect(),
            ));
        };
        let sql = match command {
            "/permissions" => "SELECT 'read' UNION ALL SELECT 'ask' UNION ALL SELECT 'yolo'",
            "/wait" => "SELECT id FROM _team_tasks ORDER BY id DESC LIMIT 50",
            "/results" => {
                "SELECT id FROM _team_tasks WHERE finished IS NOT NULL ORDER BY id DESC LIMIT 50"
            }
            "/send" => "SELECT name FROM _team_agents WHERE active",
            "/assign" => "SELECT name FROM _team_agents WHERE active AND kind!='temporary'",
            "/skill" => "SELECT DISTINCT skill FROM skills ORDER BY skill",
            "/mcp" => "SELECT name FROM _mcp_servers ORDER BY name",
            "/switch" => &format!(
                "SELECT session FROM _log WHERE {CHAT_USER} GROUP BY session ORDER BY max(id) DESC LIMIT 50"
            ),
            "/forget" => "SELECT id FROM walnut_memory ORDER BY id DESC",
            "/cancel" => "SELECT id FROM _schedules WHERE due_at IS NOT NULL ORDER BY id DESC",
            "/result" => {
                "SELECT id FROM _jobs WHERE done AND turn_id IS NOT NULL ORDER BY id DESC LIMIT 50"
            }
            "/undo" => "SELECT DISTINCT turn FROM _undo ORDER BY turn DESC LIMIT 50",
            "/fs" => "SELECT path FROM fs_entries WHERE kind='file' ORDER BY path LIMIT 50",
            _ => return Ok((0, Vec::new())),
        };
        let values = self
            .db
            .as_ref()
            .and_then(|db| db.column::<Value>(sql, []).ok())
            .unwrap_or_default();
        Ok((
            command.len() + 1,
            values
                .iter()
                .map(terminal::text)
                .filter(|v| v.starts_with(prefix))
                .map(|v| Pair {
                    display: v.clone(),
                    replacement: v,
                })
                .collect(),
        ))
    }
}

fn readline(mut editor: Editor<(), DefaultHistory>, prompt: &str) -> Result<Option<String>> {
    let printer = editor.create_external_printer();
    terminal::reading(printer, || editor.readline(prompt))
        .map(Some)
        .or_else(|e| match e {
            ReadlineError::Interrupted => {
                runtime::INTERRUPT.store(false, Ordering::SeqCst);
                Ok(None)
            }
            ReadlineError::Eof => Ok(None),
            other => Err(other.into()),
        })
}

fn ask(prompt: &str) -> Result<Option<String>> {
    readline(Editor::new()?, prompt)
}

fn warn_yolo() {
    say(
        RED,
        "  YOLO · commands, edits, schedules and destructive SQL run without approval",
    );
}

fn answer(prompt: &str, extra: &[&str]) -> Option<String> {
    let _ = rustix::termios::tcflush(io::stdin(), rustix::termios::QueueSelector::IFlush);
    loop {
        let line = ask(prompt).ok().flatten()?.trim().to_lowercase();
        match line.as_str() {
            "" | "y" | "yes" => return Some("y".into()),
            "n" | "no" => return None,
            "yolo" => {
                local::yolo();
                warn_yolo();
                return Some("y".into());
            }
            other if extra.contains(&other) => return Some(line),
            _ => say(GOLD, "  Enter one of the choices."),
        }
    }
}

fn approve(description: &str) -> bool {
    terminal::pause(|| {
        terminal::wrapped(GOLD, description);
        terminal::program("blocked", Some("permission"), Some(description));
        answer("  Approve? [Y/n/yolo] > ", &[]).is_some()
    })
}

pub fn local_prompt(action: Option<&str>) -> local::Choice {
    terminal::pause(|| {
        let description = action.map(str::to_owned).unwrap_or_else(|| {
            let cwd = std::env::current_dir().unwrap_or_default();
            format!("Read files in {cwd:?}?")
        });
        println!();
        say(GOLD, &description);
        terminal::program("blocked", Some("permission"), Some(&description));
        let git = action.is_none() && local::repository_available();
        if action.is_some() {
            say(GREEN, "  y  Approve once");
            say(GREEN, "  n  Deny");
            say(GREEN, "  r  Skip · allow folder reads only for this chat");
        } else {
            say(GREEN, "  y  Allow reads · ask for edits and commands");
            say(GREEN, "  n  Deny");
            say(GREEN, "  r  Read only · block edits and commands");
            if git {
                say(
                    GREEN,
                    "  g  Read only with Git status, history and diffs, including hidden tracked files",
                );
            }
        }
        say(RED, "  yolo  Approve everything in this chat");
        terminal::wrapped(
            MUTED,
            "Reads cover this chat and its agents. Excerpts go to the model and journal.",
        );
        let (prompt, extra): (_, &[&str]) = if git {
            ("  Approve? [Y/n/r/g/yolo] > ", &["r", "g"])
        } else {
            ("  Approve? [Y/n/r/yolo] > ", &["r"])
        };
        match answer(prompt, extra).as_deref() {
            Some("y") => local::Choice::Allow,
            Some("g") => {
                local::with(|a| {
                    a.permissions.insert("repository".into());
                });
                local::Choice::ReadOnly
            }
            Some(_) => {
                say(
                    GREEN,
                    "  Local files · read only · /permissions ask to reset",
                );
                local::Choice::ReadOnly
            }
            None => local::Choice::Deny,
        }
    })
}

fn pick(description: &str, options: &[&str]) -> Option<usize> {
    terminal::pause(|| {
        println!();
        terminal::wrapped(GOLD, description);
        terminal::program("blocked", Some("permission"), Some(description));
        for (i, option) in options.iter().enumerate() {
            println!("  {:>2}. {option}", i + 1);
        }
        let line = ask(&format!("  Choose 1-{} > ", options.len()))
            .ok()
            .flatten()?;
        let n: usize = line.trim().parse().ok()?;
        (1..=options.len()).contains(&n).then(|| n - 1)
    })
}

const RUNNING: &str = "  Running in another process · /new for a separate chat";

fn fresh(db: &Connection) -> Result<String> {
    Ok(db.scalar(
        "SELECT strftime('%Y%m%d-%H%M%S-','now','localtime')||lower(hex(randomblob(2)))",
        [],
    )?)
}

fn last_session(db: &Connection) -> Result<Option<String>> {
    if store::is_nut(db)? {
        return Ok(db
            .scalar(
                &format!("SELECT session FROM _log WHERE {CHAT_USER} ORDER BY id DESC LIMIT 1"),
                [],
            )
            .optional()?);
    }
    let Ok((path, device, inode)) = local::root() else {
        return Ok(None);
    };
    Ok(db
        .scalar(
            &format!("SELECT session FROM _log u JOIN _turn_roots r ON r.turn=u.id
                WHERE {CHAT_USER} AND (r.path,r.device,r.inode)=(?,?,?)
                AND NOT EXISTS(SELECT 1 FROM _log n WHERE n.session=u.session AND n.kind='user' AND n.id>u.id)
                ORDER BY u.id DESC LIMIT 1"),
            params![path,device,inode],
        )
        .optional()?)
}

fn recent_models(names: &[String]) -> Result<Vec<String>> {
    let pattern = regex::Regex::new(
        r"^gpt-(\d+)(?:\.(\d+))?(?:-(astra|sol|terra|luna|mini|nano|pro|codex))?$",
    )?;
    let mut families: BTreeMap<Option<String>, Family> = BTreeMap::new();
    for name in names {
        if let Some(c) = pattern.captures(name) {
            let major = c[1].parse()?;
            let minor = c.get(2).map_or(Ok(0), |m| m.as_str().parse())?;
            families
                .entry(c.get(3).map(|m| m.as_str().to_string()))
                .or_default()
                .push(((major, minor), name.clone()));
        }
    }
    let mut latest: Vec<Family> = families
        .into_values()
        .map(|mut models| {
            models.sort_by(|a, b| b.cmp(a));
            models.truncate(2);
            models
        })
        .collect();
    latest.sort_by(|a, b| b.cmp(a));
    Ok(latest.into_iter().flatten().map(|(_, name)| name).collect())
}

fn listed(db: &Connection, name: &str) -> Result<Vec<String>> {
    let endpoint = crate::provider::named(db, name)?.unwrap_or_default();
    let models = crate::model::models(&endpoint)?;
    let recent = recent_models(&models)?;
    let models = if recent.is_empty() { models } else { recent };
    Ok(models
        .iter()
        .map(|m| crate::provider::qualify(name, m))
        .collect())
}

fn available(db: &Connection) -> Result<Vec<String>> {
    let (mut found, mut failures) = (Vec::new(), Vec::new());
    for name in std::iter::once(String::new()).chain(crate::provider::names(db)?) {
        match listed(db, &name) {
            Ok(models) => found.extend(models),
            Err(e) if name.is_empty() => failures.push(format!("default provider: {e}")),
            Err(e) => failures.push(format!("{name}: {e}")),
        }
    }
    if found.is_empty() && !failures.is_empty() {
        return Err(failures.join("; ").into());
    }
    for failure in failures {
        say(MUTED, &format!("  No models from {failure}"));
    }
    Ok(found)
}

fn resumes(line: &str) -> bool {
    let line = line.to_lowercase();
    let line = line.trim_matches(|c: char| !c.is_alphanumeric());
    matches!(
        line,
        "continue"
            | "continue now"
            | "please continue"
            | "resume"
            | "go on"
            | "keep going"
            | "retry"
            | "try again"
    )
}

fn choose<'a>(title: &str, options: &[(&'a str, &str)], default: &str) -> Result<Option<&'a str>> {
    let labels: Vec<&str> = options.iter().map(|&(_, label)| label).collect();
    let marked = options
        .iter()
        .position(|&(value, _)| value == default)
        .unwrap_or(0);
    Ok(terminal::menu(title, &labels, marked)?.map(|index| options[index].0))
}

struct Chat<'a> {
    db: Connection,
    path: PathBuf,
    session: String,
    grants: &'a [String],
    interactive: bool,
}

impl Chat<'_> {
    fn cfg(&self, key: &str) -> Result<String> {
        let defaults = store::defaults()?;
        Ok(self
            .db
            .scalar("SELECT CAST(v AS TEXT) FROM _config WHERE k=?", [key])
            .optional()?
            .or_else(|| {
                defaults
                    .iter()
                    .find(|(k, _, _)| k == key)
                    .map(|(_, v, _)| v.clone())
            })
            .unwrap_or_default())
    }

    fn open(&mut self, session: Option<String>) -> Result<()> {
        self.session = session.map_or_else(|| fresh(&self.db), Ok)?;
        local::configure(
            self.grants,
            self.interactive.then_some(approve as local::Approve),
        );
        local::with(|a| a.pick = self.interactive.then_some(pick as local::Pick));
        if !self.interactive {
            return Ok(());
        }
        let fixed = self.cfg("effort_mode")? == "fixed" || self.cfg("route")? == "0";
        let effort = if fixed {
            self.cfg("effort")?
        } else {
            "auto".into()
        };
        terminal::heading(&format!(
            "{} · {} · effort {effort}",
            env!("CARGO_PKG_VERSION"),
            self.cfg("model")?
        ));
        say(MUTED, "  /whatsnew  Release highlights and examples");
        say(
            MUTED,
            &format!("  {}  ·  {}", self.session, self.path.display()),
        );
        if self.grants.iter().any(|g| g == "yolo") {
            warn_yolo();
        } else if !self.grants.is_empty() {
            say(
                GOLD,
                &format!("  Allowed in this chat · {}", self.grants.join(", ")),
            );
        }
        if local::with(|a| a.ask_local) {
            say(
                MUTED,
                "  Local access · ask first · /permissions read for read-only access",
            );
        }
        if self
            .db
            .scalar::<bool>("SELECT EXISTS(SELECT 1 FROM _mcp_servers)", [])?
        {
            let on = crate::mcp::attached(&self.db, &self.session)?;
            say(
                MUTED,
                &format!(
                    "  MCP · {}",
                    if on.is_empty() {
                        "none attached · /mcp to choose".into()
                    } else {
                        on.join(", ")
                    }
                ),
            );
        }
        let previous: Option<(String, Option<String>)> = self
            .db
            .tuple("SELECT json_extract(u.body,'$'),(SELECT json_extract(e.body,'$.answer') FROM _log e WHERE e.session=u.session AND e.turn=u.id AND e.kind='end') FROM _log u WHERE u.session=? AND u.kind='user' ORDER BY u.id DESC LIMIT 1",
                [&self.session])
            .optional()?;
        if previous.is_none()
            && !self
                .db
                .scalar::<bool>("SELECT EXISTS(SELECT 1 FROM _log)", [])?
        {
            say(
                MUTED,
                "  Try /attach PATH with a sample file, then ask what needs checking. Use /overview to review your work.",
            );
        }
        if let Some((asked, answer)) = previous {
            say(
                MUTED,
                &format!(
                    "  Continuing chat · you asked   {:.80}",
                    local::flat(&asked)
                ),
            );
            match answer {
                Some(answer) => say(
                    MUTED,
                    &format!("  Last reply   {:.90}", local::flat(&answer)),
                ),
                None => say(
                    GOLD,
                    if self.running()? {
                        RUNNING
                    } else {
                        "  Unfinished turn · /resume to continue"
                    },
                ),
            }
        }
        println!(
            "{}{}{}{}{}{}{}{}\n",
            paint(GREEN, "  /"),
            paint(MUTED, "  commands   "),
            paint(GREEN, "/new"),
            paint(MUTED, "  fresh chat   "),
            paint(GREEN, "Tab"),
            paint(MUTED, "  complete   "),
            paint(GREEN, "Ctrl+D"),
            paint(MUTED, "  exit"),
        );
        Ok(())
    }

    fn open_turn(&self) -> Result<Option<i64>> {
        runtime::open_turn(&self.db, &self.session)
    }

    fn running(&self) -> Result<bool> {
        match self.open_turn()? {
            Some(turn) => runtime::running(&self.db, &self.session, turn),
            None => Ok(false),
        }
    }

    fn show_if_any(&self, sql: &str) -> Result<()> {
        let mut stmt = self.db.prepare(sql)?;
        let data = terminal::data(&mut stmt, [])?;
        if !data.is_empty() {
            rows(&data, &stmt.column_names().collect::<Vec<_>>());
        }
        Ok(())
    }

    fn work(&mut self, message: Option<&str>) -> Result<i32> {
        let started = Instant::now();
        let turn = match message {
            Some(text) => {
                let granted: Vec<String> = local::with(|a| a.permissions.iter().cloned().collect());
                runtime::start(&mut self.db, &self.session, text, &granted)?
            }
            None => match self.open_turn()? {
                Some(turn) => turn,
                None => {
                    say(GOLD, "  No unfinished work.");
                    return Ok(0);
                }
            },
        };
        let (answer, waiting) = {
            let _progress = terminal::Progress::start(&self.path, turn);
            (
                runtime::run(&mut self.db, &self.session, turn).map_err(|e| {
                    if e.to_string() == "session busy" {
                        runtime::busy(&self.db, &self.session).into()
                    } else {
                        e
                    }
                })?,
                terminal::waiting(),
            )
        };
        let Some(answer) = answer else {
            let Some(turn) = self.open_turn()? else {
                say(GOLD, "  No unfinished work.");
                return Ok(0);
            };
            if let Some(q) = crate::questions::pending(&self.db, turn)? {
                say(
                    GOLD,
                    &format!("  {} · /answer QID TEXT", terminal::show(&q)),
                );
                return Ok(3);
            }
            let waiting: bool = self.db.scalar(
                "SELECT EXISTS(SELECT 1 FROM _team_waits WHERE turn=?)",
                [turn],
            )?;
            let (state, label, note) = if waiting {
                (
                    "working",
                    Some("Waiting for agents"),
                    "  Waiting for agents · /tree for status · /budget for limits · /resume to retry",
                )
            } else {
                (
                    "idle",
                    Some("Paused until walnut worker --once"),
                    "  Paused · run walnut worker --once when due",
                )
            };
            terminal::hold(state, label);
            say(GOLD, note);
            return Ok(3);
        };
        println!(
            "{}{}",
            paint(GOLD, "  Walnut"),
            paint(
                MUTED,
                &if waiting.is_zero() {
                    format!("   {:.1}s", started.elapsed().as_secs_f64())
                } else {
                    format!(
                        "   {:.1}s active · {:.1}s waiting for input",
                        started.elapsed().saturating_sub(waiting).as_secs_f64(),
                        waiting.as_secs_f64()
                    )
                }
            )
        );
        terminal::answer(&answer);
        terminal::hold("done", answer.lines().find(|l| !l.trim().is_empty()));
        say(
            MUTED,
            &format!("  {}", terminal::stats(&self.db, turn)?.usage),
        );
        for (count, error) in self.db.tuples::<(i64, String)>(
            "SELECT count(*),coalesce(t.error,'no details') FROM _team_tasks t JOIN _team_budgets b ON b.id=t.budget
             WHERE b.scope=? AND t.state='failed' GROUP BY 2 ORDER BY min(t.id)",
            [format!("turn:{turn}")],
        )? {
            let unit = if count == 1 { "agent" } else { "agents" };
            terminal::wrapped(GOLD, &format!("{count} {unit} failed · {error}"));
        }
        println!();
        crate::outbox::deliver(&self.db)?;
        Ok(0)
    }

    fn permissions(&self) {
        let (granted, ask) = local::with(|a| (a.permissions.clone(), a.ask_local));
        let listed: Vec<&str> = granted.iter().map(String::as_str).collect();
        println!(
            "  {}",
            if listed.is_empty() {
                "Default workspace access".into()
            } else {
                listed.join(", ")
            }
        );
        if granted.contains("yolo") {
            warn_yolo();
        }
        if granted.contains("local")
            && !ask
            && !granted.contains("review")
            && !granted.contains("yolo")
        {
            say(
                GREEN,
                "  Local files · read only · edits and commands blocked",
            );
        }
        if ask || granted.contains("review") {
            println!("  Edits and commands require approval for each action.");
            if !granted.contains("local") {
                println!("  Local reads require approval for this chat.");
            }
        }
        if granted.contains("local") {
            println!(
                "  Local folder {}",
                std::env::current_dir().unwrap_or_default().display()
            );
        }
    }

    fn model(&mut self) -> Result<()> {
        say(MUTED, "  Loading models…");
        let models = available(&self.db)?;
        if models.is_empty() {
            say(
                GOLD,
                "  No models found. Use walnut config model MODEL_ID to set one manually.",
            );
            return Ok(());
        }
        let current = self.cfg("model")?;
        let options: Vec<_> = models.iter().map(|m| (m.as_str(), m.as_str())).collect();
        let Some(model) = choose("Model", &options, &current)? else {
            return Ok(());
        };
        let fixed = self.cfg("effort_mode")? == "fixed";
        let efforts = [
            ("auto", "Auto · use routing settings"),
            ("low", "Low"),
            ("medium", "Medium"),
            ("high", "High"),
        ];
        let marked = if fixed {
            self.cfg("effort")?
        } else {
            "auto".into()
        };
        let Some(effort) = choose("Reasoning effort", &efforts, &marked)? else {
            return Ok(());
        };
        let tx = self.db.immediate()?;
        let mode = if effort == "auto" { "auto" } else { "fixed" };
        {
            let mut set = tx.prepare("INSERT OR REPLACE INTO _config VALUES (?,?)")?;
            set.execute(["model", model])?;
            set.execute(["effort_mode", mode])?;
            if mode == "fixed" {
                set.execute(["effort", effort])?;
            }
        }
        tx.commit()?;
        let worker = self.cfg("team_model")?;
        if worker.is_empty() {
            say(GREEN, &format!("  {model} · effort {effort}"));
        } else {
            say(
                GREEN,
                &format!("  {model} · effort {effort} · workers {worker}"),
            );
        }
        Ok(())
    }

    fn team_config(&mut self) -> Result<()> {
        loop {
            let worker = self.cfg("team_model")?;
            let allowed = self.cfg("team_models")?;
            let workers = crate::store::cfg(&self.db, "team_workers", 4)?;
            let max_agents = crate::store::cfg(&self.db, "team_max_agents", 5)?;
            let isolate = crate::store::cfg(&self.db, "team_isolate", 0)? != 0;
            let w_label = if worker.is_empty() {
                "same as orchestrator".to_string()
            } else {
                worker.clone()
            };
            let a_label = if allowed.is_empty() {
                "any".to_string()
            } else {
                allowed.clone()
            };
            let items = [
                ("worker", format!("Worker default model · {w_label}")),
                ("allowed", format!("Allowed task models · {a_label}")),
                (
                    "size",
                    format!("Concurrency & cap · {workers} workers / {max_agents} agents"),
                ),
                (
                    "isolate",
                    format!(
                        "Default branch isolation · {}",
                        if isolate { "on" } else { "off" }
                    ),
                ),
            ];
            let opts: Vec<(&str, &str)> = items.iter().map(|(k, v)| (*k, v.as_str())).collect();
            let Some(choice) = choose("Swarm settings", &opts, "worker")? else {
                return Ok(());
            };
            match choice {
                "worker" => {
                    say(MUTED, "  Loading models…");
                    let models = available(&self.db)?;
                    let mut opts = vec![("", "Same as orchestrator")];
                    for m in &models {
                        opts.push((m.as_str(), m.as_str()));
                    }
                    let Some(picked) = choose("Default worker model", &opts, &worker)? else {
                        continue;
                    };
                    self.db.execute(
                        "INSERT OR REPLACE INTO _config VALUES ('team_model',?)",
                        [picked],
                    )?;
                    say(
                        GREEN,
                        &format!(
                            "  Worker model · {}",
                            if picked.is_empty() {
                                "same as orchestrator"
                            } else {
                                picked
                            }
                        ),
                    );
                }
                "allowed" => {
                    say(MUTED, "  Loading models…");
                    let models = available(&self.db)?;
                    let mut current: Vec<String> = allowed
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .collect();
                    let mut labels: Vec<(String, String)> =
                        vec![(String::new(), "Any model (clear allowlist)".to_string())];
                    for m in &models {
                        let on = current.iter().any(|c| c == m);
                        labels.push((m.clone(), format!("{} {m}", if on { "●" } else { "○" })));
                    }
                    let opts: Vec<(&str, &str)> = labels
                        .iter()
                        .map(|(k, v)| (k.as_str(), v.as_str()))
                        .collect();
                    let Some(picked) = choose("Toggle allowed task model", &opts, "")? else {
                        continue;
                    };
                    if picked.is_empty() {
                        current.clear();
                    } else if let Some(pos) = current.iter().position(|c| c == picked) {
                        current.remove(pos);
                    } else {
                        current.push(picked.to_string());
                    }
                    let joined = current.join(",");
                    self.db.execute(
                        "INSERT OR REPLACE INTO _config VALUES ('team_models',?)",
                        [&joined],
                    )?;
                    say(
                        GREEN,
                        &format!(
                            "  Allowed task models · {}",
                            if joined.is_empty() { "any" } else { &joined }
                        ),
                    );
                }
                "size" => {
                    let presets = [
                        ("4:5", "4 workers · 5 agents (default)"),
                        ("4:8", "4 workers · 8 agents"),
                        ("6:12", "6 workers · 12 agents"),
                        ("8:16", "8 workers · 16 agents"),
                    ];
                    let cur = format!("{workers}:{max_agents}");
                    let Some(picked) = choose("Swarm concurrency & cap", &presets, &cur)? else {
                        continue;
                    };
                    if let Some((w, m)) = picked.split_once(':') {
                        let tx = self.db.immediate()?;
                        tx.execute(
                            "INSERT OR REPLACE INTO _config VALUES ('team_workers',?)",
                            [w],
                        )?;
                        tx.execute(
                            "INSERT OR REPLACE INTO _config VALUES ('team_max_agents',?)",
                            [m],
                        )?;
                        tx.commit()?;
                        say(GREEN, &format!("  {w} workers · {m} agents"));
                    }
                }
                "isolate" => {
                    let next = if isolate { "0" } else { "1" };
                    self.db.execute(
                        "INSERT OR REPLACE INTO _config VALUES ('team_isolate',?)",
                        [next],
                    )?;
                    say(
                        GREEN,
                        &format!(
                            "  Default branch isolation · {}",
                            if next == "1" { "on" } else { "off" }
                        ),
                    );
                }
                _ => return Ok(()),
            }
        }
    }

    fn mcp(&mut self, name: Option<&str>) -> Result<()> {
        let servers: Vec<(String, String)> = self.db.tuples(
            "SELECT name,name||coalesce(' · '||nullif(nullif(title,''),name),'')||' · '||(SELECT count(*) FROM _mcp_tools t WHERE t.server=s.name)||' tools · '||policy
               ||CASE WHEN error IS NOT NULL THEN ' · refresh failed' ELSE '' END FROM _mcp_servers s ORDER BY name",
            [],
        )?;
        if servers.is_empty() {
            say(
                GOLD,
                "  No MCP servers. Add one with walnut mcp add NAME -- COMMAND ARGS",
            );
            return Ok(());
        }
        let attached = |chat: &Self| crate::mcp::attached(&chat.db, &chat.session);
        match name {
            Some(name) if !servers.iter().any(|(n, _)| n == name) => {
                say(GOLD, "  Use a server name from /mcp.");
                return Ok(());
            }
            Some(name) => {
                let on = !attached(self)?.iter().any(|n| n == name);
                crate::mcp::attach(&mut self.db, &self.session, name, on)?;
            }
            None => {
                let mut marked = servers[0].0.as_str();
                loop {
                    let on = attached(self)?;
                    let labels: Vec<String> = servers
                        .iter()
                        .map(|(n, l)| format!("[{}] {l}", if on.contains(n) { "x" } else { " " }))
                        .collect();
                    let mut options: Vec<(&str, &str)> = servers
                        .iter()
                        .zip(&labels)
                        .map(|((n, _), l)| (n.as_str(), l.as_str()))
                        .collect();
                    options.push(("", "Done"));
                    match choose(
                        "MCP servers for this chat · choose one to attach or detach",
                        &options,
                        marked,
                    )? {
                        None | Some("") => break,
                        Some(choice) => {
                            let flip = !on.iter().any(|n| n == choice);
                            crate::mcp::attach(&mut self.db, &self.session, choice, flip)?;
                            marked = "";
                        }
                    }
                }
            }
        }
        let on = attached(self)?;
        say(
            GREEN,
            &format!(
                "  MCP · {}",
                if on.is_empty() {
                    "none attached".into()
                } else {
                    on.join(", ")
                }
            ),
        );
        Ok(())
    }

    fn team(&mut self, command: &str, value: &str) -> Result<()> {
        let op = &command[1..];
        let mut args = vec![op.to_string()];
        args.extend(value.split_whitespace().map(String::from));
        if crate::team::is_report(op) {
            let (sql, id) = crate::team::query(op, &args[1..])?;
            return Output::Report.show(&self.db, &sql, rusqlite::params_from_iter(id));
        }
        if command == "/wait" && args.len() > 1 {
            let result = crate::team::wait(&mut self.db, &args[1])?;
            let row = result.map(|(id, state, text)| {
                vec![Value::Integer(id), Value::Text(state), Value::Text(text)]
            });
            rows(row.as_slice(), TASK_HEADERS);
            return Ok(());
        }
        let out = crate::team::invoke(&mut self.db, &args, &self.session)?;
        match command {
            "/spawn" | "/assign" => {
                let task: i64 = self.db.scalar("SELECT ?->>'task'", [&out])?;
                println!("  Task {task} queued · /wait {task} or run walnut worker");
            }
            _ => println!("{}", terminal::show(&out)),
        }
        Ok(())
    }

    fn watch(&self, job: i64) -> Result<()> {
        let mut stmt = self.db.prepare(crate::team::RESULT)?;
        let mut previous = None;
        loop {
            let current = terminal::data(&mut stmt, [job])?;
            if current.is_empty() {
                return Err("unknown task".into());
            }
            if previous.as_ref() != Some(&current) {
                rows(&current, TASK_HEADERS);
            }
            let open = matches!(&current[0][1], Value::Text(s) if s == "queued" || s == "running");
            previous = Some(current);
            if !open {
                return Ok(());
            }
            for _ in 0..10 {
                if runtime::interrupted() {
                    return Err("interrupted".into());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }

    fn handle(&mut self, line: &str) -> Result<bool> {
        let (command, value) = line.split_once(' ').unwrap_or((line, ""));
        let has = |g: &str| self.grants.iter().any(|s| s == g);
        match (line, command) {
            ("/exit" | "/quit", _) => return Ok(true),
            ("/whatsnew", _) => print!("{}", crate::WHATS_NEW),
            (_, "/attach") => {
                let info = crate::artifact::ingest(&mut self.db, value.trim())?;
                println!("Saved artifact {info}");
            }
            ("/help" | "/help all", _) => {
                terminal::listing(COMMON);
                if value == "all" {
                    terminal::listing(MORE);
                }
                say(
                    MUTED,
                    "  End a line with a backslash to keep writing.\n  Paste a file in a block: a line with ```name.csv, the content, then a line with ```.\n",
                );
            }
            ("/model", _) => self.model()?,
            ("/providers", _) => self.providers()?,
            ("/team", _) => self.team_config()?,
            ("/info", _) => crate::workspace::info(&self.path)?,
            ("/overview", _) => {
                crate::workspace::info(&self.path)?;
                self.show_if_any(include_str!("../sql/overview.sql"))?;
                self.show_if_any("SELECT id AS Artifact,name AS File FROM _artifacts ORDER BY id DESC LIMIT 5")?;
                say(MUTED, "  /skills · /skill NAME · /tasks · /history · /show TURN");
            }
            ("/new", _) => self.open(None)?,
            ("/sessions", _) => Output::Table.show(&self.db, &crate::owner::SESSIONS, [])?,
            (_, "/switch") => {
                let exists: bool = self.db.scalar(
                    "SELECT EXISTS(SELECT 1 FROM _log WHERE session=? AND kind='user')",
                    [value],
                )?;
                if !exists || !runtime::is_chat(value) {
                    say(GOLD, "  Use an ID from /sessions.");
                } else {
                    let folder: Option<String> = self.db.scalar("SELECT r.path FROM _log u LEFT JOIN _turn_roots r ON r.turn=u.id WHERE u.session=? AND u.kind='user' ORDER BY id DESC LIMIT 1",[value])?;
                    say(MUTED, &format!("  Previous folder · {:?}", folder.as_deref().unwrap_or("unknown")));
                    self.open(Some(value.into()))?;
                }
            }
            ("/permissions", _) => self.permissions(),
            ("/permissions yolo", _) if self.interactive => {
                local::yolo();
                self.permissions();
            }
            ("/permissions ask", _)
                if self.interactive
                    && has("local")
                    && !has("yolo")
                    && local::with(|a| a.permissions.contains("yolo")) =>
            {
                local::with(|a| a.permissions = self.grants.iter().cloned().collect());
                self.permissions();
            }
            ("/permissions read" | "/permissions ask", _)
                if self.interactive && !has("local") =>
            {
                if value == "read" {
                    local::read_only();
                    terminal::wrapped(
                        MUTED,
                        "Reads cover this chat and its agents. Excerpts go to the model and journal.",
                    );
                } else {
                    local::with(|a| {
                        a.permissions.remove("yolo");
                        a.permissions.remove("local");
                        a.permissions.remove("repository");
                        a.ask_local = true;
                        a.declined = false;
                    });
                }
                self.permissions();
            }
            (_, "/permissions") => say(GOLD, "Use /permissions yolo, or use /permissions read or ask in a chat without local access flags."),
            ("/mcp", _) => self.mcp(None)?,
            (_, "/mcp") => self.mcp(Some(value.trim()))?,
            ("/clock", _) => println!("{}", crate::model::clock()),
            (_, "/show") => crate::owner::show_turn(&self.db,value.trim(),Some(&self.session))?,
            ("/history", _) => Output::Table.show(&self.db, "SELECT turn AS Turn,datetime(at,'unixepoch','localtime') AS [Local time],substr(json_extract(body,'$'),1,120) AS Question FROM _log WHERE session=? AND kind='user' ORDER BY id DESC LIMIT 20", [&self.session])?,
            ("/memory", _) => Output::Table.show(&self.db, "SELECT id AS ID,fact AS Preference FROM walnut_memory ORDER BY id DESC", [])?,
            (_, "/remember") if !value.trim().is_empty() => {
                self.db.execute(
                    "INSERT OR IGNORE INTO walnut_memory(fact) VALUES (?)",
                    [value.trim()],
                )?;
                println!("  Saved.");
            }
            (_, "/forget") => {
                let deleted = self.db.execute(
                    "DELETE FROM walnut_memory WHERE id=?",
                    [value.parse::<i64>()?],
                )?;
                println!(
                    "{}",
                    if deleted > 0 {
                        "  Removed from preferences. History remains."
                    } else {
                        "  Unknown preference."
                    }
                );
            }
            ("/artifacts", _) | (_, "/files") => {
                if value.is_empty() {
                    Output::Table.show(&self.db, crate::artifact::LIST, [])?;
                    self.show_if_any("SELECT path AS Workspace,size AS Bytes,substr(coalesce(blob_sha256,''),1,12) AS SHA256 FROM fs_entries WHERE kind='file' ORDER BY path LIMIT 50")?;
                }
                if command == "/artifacts" {
                    return Ok(false);
                }
                local::with(|a| a.declined = false);
                if local::allow_reads() {
                    println!(
                        "{}",
                        terminal::show(&local::read_local(if value.is_empty() { "." } else { value }, 0, 40000, None)?)
                    );
                }
            }
            (_, "/fs") => {
                let target = value.trim();
                if target.is_empty() {
                    Output::Table.show(
                        &self.db,
                        "SELECT path AS Path,kind AS Kind,size AS Bytes,substr(coalesce(blob_sha256,''),1,12) AS SHA256 FROM fs_entries ORDER BY path LIMIT 100",
                        [],
                    )?;
                } else {
                    println!("{}", terminal::show(&crate::wasm::vfs::read_text(&self.db, target)?));
                }
            }
            (_, "/wasm") => {
                let parts: Vec<&str> = value.split_whitespace().collect();
                match parts.as_slice() {
                    [] => {
                        Output::Table.show(
                            &self.db,
                            "SELECT name AS Module,length(wasm) AS Bytes,substr(digest,1,12) AS Digest FROM _wasm_artifacts ORDER BY created DESC, name LIMIT 50",
                            [],
                        )?;
                        self.show_if_any("SELECT id AS Branch,label AS Label,state AS State,parent_turn AS Turn FROM _wasm_branches ORDER BY rowid DESC LIMIT 20")?;
                        self.show_if_any("SELECT turn AS Turn,call_id AS Call,count(*) AS Effects,sum(CASE WHEN ok=0 THEN 1 ELSE 0 END) AS Errors,sum(fuel_used) AS Fuel FROM _wasm_effects GROUP BY turn,call_id ORDER BY turn DESC, rowid DESC LIMIT 20")?;
                        self.show_if_any("SELECT turn AS Turn,skill AS Skill,language AS Lang,round(seconds,4) AS Sec FROM _skill_runs WHERE ok=0 ORDER BY rowid DESC LIMIT 10")?;
                    }
                    ["branches"] => {
                        Output::Table.show(
                            &self.db,
                            "SELECT id AS Branch,label AS Label,state AS State,parent_turn AS Turn,diff_summary AS Summary FROM _wasm_branches ORDER BY rowid DESC LIMIT 30",
                            [],
                        )?;
                    }
                    ["effects"] => {
                        Output::Table.show(&self.db, &format!("SELECT {EFFECTS} ORDER BY rowid DESC LIMIT 30"), [])?;
                    }
                    ["effects", turn_str] => {
                        Output::Table.show(&self.db, &format!("SELECT {EFFECTS} WHERE turn=? ORDER BY seq LIMIT 50"), [turn_str.parse::<i64>()?])?;
                    }
                    ["replay", turn_str, call_id] => {
                        let t: i64 = turn_str.parse()?;
                        let (replayed, recorded) =
                            crate::wasm::runtime::replay_logged(&mut self.db, t, call_id)?;
                        let replayed = replayed.unwrap_or_else(|e| format!("error: {e}"));
                        println!("  replayed: {replayed}");
                        if let Some(rec) = recorded {
                            println!("  recorded: {rec}");
                            println!("  parity:   {}", replayed == rec);
                        }
                    }
                    _ => {
                        return Err(
                            "usage: /wasm [effects [turn] | replay <turn> <call_id> | branches]"
                                .into(),
                        );
                    }
                }
            }
            (_, "/skill") => Output::Table.show(&self.db, "SELECT section AS Section,body AS Body FROM skills WHERE skill=?", [value])?,
            (_, "/undo") => {
                let turn: Option<i64> = if value.is_empty() {
                    self.db.scalar("SELECT max(turn) FROM _undo", [])?
                } else {
                    Some(value.parse()?)
                };
                let changes: i64 = self
                    .db
                    .scalar("SELECT count(*) FROM _undo WHERE turn=?", [turn])?;
                let files: String = self.db.scalar(
                    "SELECT coalesce(', including local files: '||group_concat(DISTINCT root||'/'||file),'') FROM _local_edits WHERE turn=?",
                    [turn],
                )?;
                if changes == 0 {
                    println!("  Nothing to undo.");
                } else if local::with(|a| a.permissions.contains("yolo"))
                    || answer(
                        &format!(
                            "  Undo {changes} changes from turn {}{files}? [Y/n/yolo] > ",
                            turn.unwrap_or_default()
                        ),
                        &[],
                    )
                    .is_some()
                {
                    let (_, n, left) = crate::owner::undo(&mut self.db, turn)?;
                    if n > 0 {
                        println!("  Reversed {n} changes.");
                    }
                    if let Some(note) = crate::owner::remaining(turn, &left) {
                        println!("  {note}");
                    }
                }
            }
            (_, "/watch" | "/cancel") if value.starts_with("task ") => {
                let job: i64 = value[5..].parse()?;
                if command == "/cancel" {
                    crate::team::invoke(
                        &mut self.db,
                        &["cancel".into(), job.to_string()],
                        &self.session,
                    )?;
                    println!("  Cancelled open assignments under task {job}.");
                } else {
                    self.watch(job)?;
                }
            }
            (_, "/spawn" | "/assign" | "/wait" | "/send") => {
                self.team(command, value)?
            }
            (_, c)
                if c.strip_prefix('/').is_some_and(crate::team::is_report)
                    && NAMES.contains(&c) =>
            {
                self.team(command, value)?
            }
            (_, "/task" | "/watch") => {
                let (interval, prompt) = if command == "/watch" {
                    let (seconds, rest) = value.split_once(' ').unwrap_or((value, ""));
                    (Some(seconds.parse::<i64>()?), rest)
                } else {
                    (None, value)
                };
                crate::schedule::validate(prompt, interval, jiff::Timestamp::now().as_second())?;
                self.db.execute(
                    "INSERT INTO _schedules(due_at,prompt,repeat_seconds) VALUES (unixepoch(),?,?)",
                    params![prompt, interval],
                )?;
                println!(
                    "  Schedule {} queued. It runs while a chat or walnut worker is open.",
                    self.db.last_insert_rowid()
                );
            }
            (_, "/cancel") => {
                crate::schedule::cancel(&mut self.db, value.parse()?)?;
                println!("  Schedule stopped. Started jobs can finish.");
            }
            (_, "/routine") => crate::routine::command(&mut self.db,&value.split_whitespace().collect::<Vec<_>>())?,
            (_, "/answer") => {
                let (id,text)=value.split_once(' ').ok_or("use /answer ID TEXT")?;
                crate::questions::answer(&mut self.db,id,text)?;
            }
            ("/tasks", _) => {
                crate::questions::list(&self.db)?;
                if crate::routine::installed(&self.db)? {crate::routine::command(&mut self.db,&["list"])?;}
                Output::Table.show(&self.db, crate::schedule::LIST, [])?;
                Output::Table.show(&self.db, crate::schedule::JOBS, [])?;
                Output::Table.show(&self.db, runtime::OPEN, [])?;
            }
            (_, "/result") => {
                let result: Option<Option<String>> = self
                    .db
                    .scalar("SELECT json_extract(l.body,'$.answer') FROM _jobs j JOIN _log l ON l.turn=j.turn_id AND l.kind='end' WHERE j.id=?",
                        [value.parse::<i64>()?])
                    .optional()?;
                match result {
                    Some(answer) => println!("{}", terminal::show(&answer.unwrap_or_else(|| "None".into()))),
                    None => println!("No result yet. Check /tasks."),
                }
            }
            ("/skills", _) => {
                Output::Table.show(&self.db, "SELECT skill AS Skill,section AS Section FROM skills ORDER BY skill,section", [])?;
                if self.db.scalar::<bool>("SELECT EXISTS(SELECT 1 FROM _proposals)", [])? {
                    println!();
                    Output::Table.show(&self.db, "SELECT id AS Proposal,skill AS Skill,state AS State,turn AS Turn FROM _proposal_states ORDER BY state='pending' DESC,id DESC LIMIT 30", [])?;
                }
            }
            ("/usage", _) => Output::Table.show(&self.db, "SELECT model AS Model,count(*) AS Calls,sum(tok_in) AS Input,sum(cached) AS Cached,sum(tok_out) AS Output,round(sum(secs),2) AS Seconds FROM _usage WHERE session=? GROUP BY model", [&self.session])?,
            ("/resume", _) => {
                self.work(None)?;
            }
            _ if line.starts_with('/')
                && command.len() > 1
                && command[1..].chars().all(char::is_alphabetic) =>
            {
                say(GOLD, "  Unknown command · /help lists commands");
            }
            _ if resumes(line) && self.open_turn()?.is_some() && !self.running()? => {
                self.work(None)?;
            }
            _ if self.open_turn()?.is_some() => say(
                GOLD,
                if self.running()? {
                    RUNNING
                } else {
                    "  Type continue for unfinished work or /new for a fresh chat."
                },
            ),
            _ => {
                println!();
                self.work(Some(line))?;
            }
        }
        Ok(false)
    }

    fn interrupted(&self) -> bool {
        runtime::INTERRUPT.swap(false, Ordering::SeqCst)
    }

    fn repl(&mut self) -> Result<bool> {
        let last: i64 = self.db.scalar(
            &format!("SELECT coalesce(max(id),0) FROM _log WHERE {CHAT_USER}"),
            [],
        )?;
        let last = last.max(crate::schedule::seen(&self.db)?);
        let _attendant = attend::Attendant::start(&self.path, last);
        let config = rustyline::Config::builder()
            .completion_type(rustyline::CompletionType::List)
            .auto_add_history(true)
            .build();
        let mut reader = Editor::<Slash, DefaultHistory>::with_config(config)?;
        reader.set_helper(Some(Slash {
            db: Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok(),
        }));
        let mut interrupted: Option<Instant> = None;
        let mut prefill = String::new();
        let mut hinted = String::new();
        loop {
            terminal::program("idle", None, None);
            let initial = std::mem::take(&mut prefill);
            let printer = reader.create_external_printer();
            let read = terminal::reading(printer, || {
                reader
                    .readline_with_initial("  › ", (&initial, ""))
                    .and_then(|first| {
                        let mut line = first.trim().to_string();
                        while line.ends_with('\\') {
                            line.pop();
                            let more = reader.readline("  · ")?;
                            line = format!("{line}\n{}", more.trim_end());
                        }
                        Ok(line)
                    })
            });
            if terminal::color() {
                terminal::emit(b"\x1b[0m\x1b[J");
            }
            let outcome = match read {
                Ok(line) if line.is_empty() => {
                    hinted.clear();
                    continue;
                }
                Ok(mut line) => {
                    interrupted = None;
                    terminal::seen();
                    let bare = format!("/{}", line.to_lowercase());
                    let hint = std::mem::take(&mut hinted);
                    if hint != bare
                        && !line.contains(char::is_whitespace)
                        && (NAMES.contains(&bare.as_str()) || bare == "/quit")
                    {
                        say(
                            MUTED,
                            &format!(
                                "  Did you mean {bare}? · Enter runs it · delete the slash to send text"
                            ),
                        );
                        hinted = bare.clone();
                        prefill = bare;
                        continue;
                    }
                    let (command, _) = line.split_once(' ').unwrap_or((&line, ""));
                    if command.starts_with('/') && !NAMES.contains(&command) {
                        let mut matches: Vec<&str> = NAMES
                            .iter()
                            .copied()
                            .filter(|n| n.starts_with(command))
                            .collect();
                        matches.sort();
                        if matches.len() > 1 {
                            say(MUTED, &format!("  Matches · {}", matches.join("  ")));
                            continue;
                        }
                        if let Some(name) = matches.first() {
                            line = format!("{name}{}", &line[command.len()..]);
                        }
                    }
                    if line == "/fresh" {
                        return Ok(true);
                    }
                    self.handle(&line)
                }
                Err(ReadlineError::Eof) => {
                    println!();
                    return Ok(false);
                }
                Err(ReadlineError::Interrupted) => {
                    hinted.clear();
                    Err("interrupted".into())
                }
                Err(e) => return Err(e.into()),
            };
            match outcome {
                Ok(true) => return Ok(false),
                Ok(false) => (),
                Err(e) if self.interrupted() || e.to_string() == "interrupted" => {
                    terminal::seen();
                    let now = Instant::now();
                    if interrupted.is_some_and(|t| now - t <= Duration::from_secs(2)) {
                        return Ok(false);
                    }
                    interrupted = Some(now);
                    let open = matches!(self.open_turn(), Ok(Some(_)));
                    say(
                        MUTED,
                        if open {
                            "\n  Interrupted · press Ctrl+C again within 2 seconds to exit · /resume for unfinished work"
                        } else {
                            "\n  Press Ctrl+C again within 2 seconds to exit"
                        },
                    );
                }
                Err(e) => {
                    terminal::hold("error", Some(&e.to_string()));
                    say(RED, &format!("  {e}"));
                }
            }
        }
    }
}

pub fn chat(args: &[String], grants: &[String]) -> Result<()> {
    let new = args.first().is_some_and(|s| s == "--new");
    let mut prompt = if new || args.first().is_some_and(|s| s == "-c") {
        args[1..].join(" ")
    } else {
        args.join(" ")
    };
    if !io::stdin().is_terminal() {
        let input = io::read_to_string(io::stdin())?;
        if !input.trim().is_empty() {
            prompt = format!("{prompt}\n\n{}", input.trim()).trim().into();
        }
    }
    let tty = crate::workspace::interactive();
    if !tty && prompt.is_empty() {
        return Ok(());
    }
    let path = store::location()?;
    let mut db = store::open()?;
    let last = if new { None } else { last_session(&db)? };
    if tty {
        runtime::trap_interrupt()?;
        let mut chat = Chat {
            db,
            path,
            session: String::new(),
            grants,
            interactive: prompt.is_empty(),
        };
        chat.open(last)?;
        if prompt.is_empty() {
            if !chat.ready()? {
                say(
                    GOLD,
                    "  The main model has no API key. Add a provider to start.",
                );
                if let Err(e) = chat.providers() {
                    say(RED, &format!("  {e}"));
                }
            }
            loop {
                let result = chat.repl();
                terminal::program_clear();
                if !result? {
                    if let Some(text) = crate::schedule::unattended(&chat.db)? {
                        say(MUTED, &format!("  {text}"));
                    }
                    return Ok(());
                }
                drop(chat.db);
                let result = crate::workspace::replace(&chat.path, None);
                chat.db = store::open()?;
                match result {
                    Ok(()) => chat.open(None)?,
                    Err(e) => say(RED, &format!("  {e}")),
                }
            }
        }
        let status = (|| -> Result<i32> {
            if chat.open_turn()?.is_some() {
                chat.work(None)?;
                if chat.open_turn()?.is_some() {
                    return Ok(3);
                }
            }
            chat.work(Some(&prompt))
        })();
        match status {
            Ok(0) => {
                terminal::program_clear();
                return Ok(());
            }
            Ok(code) => {
                terminal::program_clear();
                std::process::exit(code);
            }
            Err(_) if chat.interrupted() => {
                terminal::program_clear();
                eprintln!("\nInterrupted. Use walnut resume to continue unfinished work.");
                std::process::exit(130)
            }
            Err(e) => {
                terminal::program("error", None, Some(&e.to_string()));
                return Err(e);
            }
        }
    }
    let session = last.map_or_else(|| fresh(&db), Ok)?;
    if let Some(turn) = runtime::open_turn(&db, &session)? {
        runtime::say(&session, &format!("  resuming turn {turn}"));
        match runtime::run(&mut db, &session, turn)? {
            Some(answer) => println!("{answer}"),
            None => {
                return Err(
                    "this session is paused; use walnut worker --once when it is due".into(),
                );
            }
        }
    }
    let turn = runtime::start(&mut db, &session, &prompt, grants)?;
    match runtime::run(&mut db, &session, turn)? {
        Some(answer) => println!("{answer}"),
        None => println!("Paused session {session}"),
    }
    crate::outbox::deliver(&db)?;
    Ok(())
}
