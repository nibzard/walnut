use crate::{
    Result,
    sandbox::{self, Binding, Policy},
    store::{self, Query},
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{collections::HashSet, time::Duration};

#[derive(deser::Serialize, deser::Deserialize, Clone, PartialEq)]
pub struct ReplyPhoto {
    pub id: i64,
    pub label: String,
}

#[derive(deser::Serialize, deser::Deserialize, Clone)]
pub struct Calculator {
    pub skill: String,
    pub value: i64,
    pub description: String,
}

#[derive(deser::Serialize, deser::Deserialize, Clone)]
pub struct Layout {
    pub photos: Vec<ReplyPhoto>,
    pub checklists: Vec<i64>,
    pub calculator: Option<Calculator>,
}

const PICTURE: &[&str] = &[
    "image", "images", "photo", "photos", "pic", "pics", "picture", "pictures",
];
const SHOW: &[&str] = &["look", "open", "see", "show", "view"];
const REFUSE: &[&str] = &[
    "delete", "don", "dont", "hide", "no", "not", "remove", "without",
];

struct Record {
    label: String,
    photo: Option<i64>,
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn score(label: &[String], terms: &[&str]) -> usize {
    terms
        .iter()
        .filter(|term| {
            label
                .iter()
                .any(|word| word == *term || (term.chars().count() > 3 && word.contains(*term)))
        })
        .count()
}

fn records(db: &Connection) -> Result<Vec<Record>> {
    let mut found = Vec::new();
    for (table, photo, label) in
        db.tuples::<(String, String, String)>(include_str!("../sql/photo-tables.sql"), [])?
    {
        let (photo, label) = (crate::undo::ident(&photo), crate::undo::ident(&label));
        let sql = format!(
            "SELECT substr(r.{label},1,200),a.id FROM main.{} r LEFT JOIN _artifacts a
             ON a.id=r.{photo} AND lower(a.format) IN ('jpg','jpeg','png','webp','gif')
             WHERE typeof(r.{label})='text' AND trim(r.{label})<>'' LIMIT 2000",
            crate::undo::ident(&table)
        );
        found.extend(
            db.tuples::<(String, Option<i64>)>(&sql, [])?
                .into_iter()
                .map(|(label, photo)| Record { label, photo }),
        );
    }
    Ok(found)
}

pub fn photos(db: &Connection, session: &str, turn: i64) -> Result<Vec<ReplyPhoto>> {
    let request: String = db.scalar(
        "SELECT coalesce(body->>'$','') FROM _log WHERE id=? AND kind='user'",
        [turn],
    )?;
    let request = words(&crate::local::clip(&request, 2000).to_lowercase());
    let asks = |list: &[&str]| request.iter().any(|word| list.contains(&word.as_str()));
    let picture = asks(PICTURE);
    if !(picture || asks(SHOW))
        || asks(REFUSE)
        || db.scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM _artifacts WHERE turn_id=?1)
             OR EXISTS(SELECT 1 FROM json_each(
                (SELECT body FROM _log WHERE turn=?1 AND kind='view' ORDER BY id DESC LIMIT 1),
                '$.view') WHERE value->'image' IS NOT NULL)",
            [turn],
        )?
    {
        return Ok(Vec::new());
    }
    let records = records(db)?;
    if records.iter().all(|record| record.photo.is_none()) {
        return Ok(Vec::new());
    }
    let joined = request.join(" ");
    let terms: Vec<&str> = crate::chat::keywords(&joined)
        .into_iter()
        .filter(|term| !PICTURE.contains(term) && !SHOW.contains(term))
        .collect();
    let scores: Vec<usize> = records
        .iter()
        .map(|record| score(&words(&record.label), &terms))
        .collect();
    let best = scores.iter().copied().max().unwrap_or_default();
    let mut chosen: Vec<&Record> = Vec::new();
    if best > 0 {
        chosen.extend(
            records
                .iter()
                .zip(&scores)
                .filter(|(_, score)| **score == best)
                .map(|(record, _)| record),
        );
    } else {
        for sql in [
            "SELECT lower(coalesce(group_concat(substr(body->>'output',1,20000),char(10)),'')) FROM _log
             WHERE session=?1 AND turn=?2 AND kind='result'",
            "SELECT lower(coalesce(group_concat(coalesce(substr(body->>'answer',1,20000),body->>'photos'),char(10)),''))
             FROM _log WHERE kind IN ('end','layout') AND turn=(SELECT max(turn) FROM _log
             WHERE session=?1 AND turn<?2 AND kind='end')",
        ] {
            let text: String = db.scalar(sql, params![session, turn])?;
            chosen.extend(
                records
                    .iter()
                    .filter(|record| text.contains(&record.label.to_lowercase())),
            );
            if !chosen.is_empty() {
                break;
            }
        }
        let labels: HashSet<&str> = chosen.iter().map(|record| record.label.as_str()).collect();
        if !picture && labels.len() > 1 {
            return Ok(Vec::new());
        }
    }
    let mut shown: Vec<ReplyPhoto> = Vec::new();
    for record in chosen {
        if let Some(id) = record.photo
            && shown.iter().all(|photo| photo.id != id)
        {
            shown.push(ReplyPhoto {
                id,
                label: record.label.clone(),
            });
        }
        if shown.len() == 4 {
            break;
        }
    }
    Ok(shown)
}

fn bullet(line: &str) -> Option<(bool, &str)> {
    let body = ["- ", "* ", "+ "]
        .iter()
        .find_map(|mark| line.strip_prefix(mark))?
        .trim();
    let boxed = body.starts_with("[ ] ") || body.to_lowercase().starts_with("[x] ");
    Some((boxed, body))
}

struct List {
    title: String,
    items: Vec<String>,
    boxed: bool,
}

fn lists(answer: &str) -> Vec<List> {
    let mut lists: Vec<List> = Vec::new();
    let (mut open, mut title) = (false, String::new());
    let mut fence: Option<&str> = None;
    for line in answer.lines().map(str::trim) {
        if let Some(mark) = fence {
            if line == mark {
                fence = None;
            }
            continue;
        }
        if let Some(mark) = ["```", "~~~"].into_iter().find(|m| line.starts_with(m)) {
            fence = Some(mark);
            open = false;
        } else if let Some((boxed, body)) = bullet(line) {
            if !open {
                lists.push(List {
                    title: std::mem::take(&mut title),
                    items: Vec::new(),
                    boxed: true,
                });
                open = true;
            }
            if let Some(list) = lists.last_mut() {
                list.items.push(body.to_owned());
                list.boxed &= boxed;
            }
        } else if !line.is_empty() {
            open = false;
            title = line.to_owned();
        }
    }
    lists
}

fn checklists(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    answer: &str,
) -> Result<Vec<i64>> {
    if store::cfg(db, "luna_layout", 1)? == 0 {
        return Ok(Vec::new());
    }
    let mut questions = Vec::new();
    for (index, list) in lists(answer).iter().enumerate() {
        if list.boxed || list.items.len() < 3 {
            continue;
        }
        let items: Vec<&str> = list
            .items
            .iter()
            .take(12)
            .map(|item| crate::local::clip(item, 80))
            .collect();
        questions.push(db.scalar::<String>(
            "SELECT json_object('name',?1,'type','predicate','instructions',?2)",
            params![
                format!("list{index}"),
                format!(
                    "Is this list a set of things to gather, buy, pack, measure or do, such as ingredients, supplies, packing items or tasks? Answer no for facts, options to choose from, examples, names of saved records and descriptions. List \"{}\": {}",
                    crate::local::clip(&list.title, 80),
                    items.join("; ")
                )
            ],
        )?);
        if questions.len() == 6 {
            break;
        }
    }
    if questions.is_empty() {
        return Ok(Vec::new());
    }
    let request: String = db.scalar(
        "SELECT coalesce(body->>'$','') FROM _log WHERE id=?",
        [turn],
    )?;
    let text = format!(
        "User: {}\n\nReply: {}",
        crate::local::clip(&request, 1000),
        crate::local::clip(answer, 6000)
    );
    let answers = match crate::decisions::judge(
        db,
        session,
        turn,
        owner,
        "layout",
        &text,
        &format!("[{}]", questions.join(",")),
    ) {
        Err(error) if error.to_string() == "interrupted" => return Ok(Vec::new()),
        other => other?,
    };
    Ok(db.column(
        "SELECT CAST(substr(key,5) AS INTEGER) FROM json_each(?)
         WHERE value->>'probability'>=0.5 ORDER BY 1",
        [answers],
    )?)
}

fn cells(output: &str) -> Option<Vec<(String, String)>> {
    let mut lines = output.strip_prefix("[1] ")?.lines();
    let (names, values) = (lines.next()?, lines.next()?);
    if lines.next().is_some() {
        return None;
    }
    let values: Vec<&str> = values.split('\t').collect();
    let names: Vec<&str> = names.split('\t').collect();
    (names.len() == values.len()).then(|| {
        names
            .iter()
            .zip(values)
            .map(|(name, value)| {
                let value = value.strip_suffix(".0").unwrap_or(value);
                ((*name).to_owned(), value.to_owned())
            })
            .collect()
    })
}

fn calculator(db: &Connection, turn: i64) -> Result<Option<Calculator>> {
    let found: Option<(String, i64, String, Option<String>)> = db
        .tuple(
            include_str!("../sql/calculator.sql"),
            params![turn, store::shipped_skills()?],
        )
        .optional()?;
    Ok(found
        .filter(|(_, _, _, output)| output.as_deref().and_then(cells).is_some())
        .map(|(skill, value, description, _)| Calculator {
            skill,
            value,
            description,
        }))
}

pub fn arrange(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    answer: &str,
) -> Result<Option<String>> {
    if !crate::model::pocket_host() || !store::is_nut(db)? {
        return Ok(None);
    }
    let layout = Layout {
        photos: photos(db, session, turn)?,
        calculator: calculator(db, turn)?,
        checklists: checklists(db, session, turn, owner, answer)?,
    };
    if layout.photos.is_empty() && layout.checklists.is_empty() && layout.calculator.is_none() {
        return Ok(None);
    }
    Ok(Some(deser_json::to_string(&layout)?))
}

pub struct View {
    pub blocks: String,
    summary: String,
}

pub fn view(db: &Connection, output: &str) -> Result<Option<View>> {
    if !output.starts_with(['{', '[']) || !db.scalar::<bool>("SELECT json_valid(?)", [output])? {
        return Ok(None);
    }
    let Some(list) =
        db.scalar::<Option<String>>(include_str!("../sql/view-blocks.sql"), [output])?
    else {
        return Ok(None);
    };
    let (problem, summary, blocks): (Option<String>, Option<String>, String) =
        db.tuple(include_str!("../sql/view.sql"), [&list])?;
    match problem {
        Some(problem) => Err(problem.into()),
        None => Ok(Some(View {
            blocks,
            summary: summary.unwrap_or_default(),
        })),
    }
}

impl View {
    pub fn note(&self) -> String {
        format!(
            "The app draws this view under your reply ({}): {}",
            self.summary,
            crate::local::clip(&self.blocks, 1500)
        )
    }
}

pub fn has_view(db: &Connection, turn: i64) -> Result<bool> {
    Ok(db.scalar(
        "SELECT EXISTS(SELECT 1 FROM _log WHERE turn=? AND kind='view')",
        [turn],
    )?)
}

pub fn redraw(db: &mut Connection, id: i64, input: &str) -> Result<String> {
    let (code, values): (String, String) = db
        .tuple(
            "SELECT body->>'code',CASE WHEN ?2='{}' AND json_type(body,'$.input') NOT IN ('null','object')
              THEN body->'input' ELSE json_patch(coalesce(body->'input','{}'),?2) END
             FROM _log WHERE id=?1 AND kind='view'",
            params![id, input],
        )
        .optional()?
        .ok_or("this view is no longer saved")?;
    let output = crate::replay::read_lua(db, &code, &values, Duration::from_secs(5))?;
    Ok(view(db, &output)?
        .ok_or("this script did not return a view")?
        .blocks)
}

pub fn calculate(db: &mut Connection, skill: &str, value: i64) -> Result<String> {
    let code: String = db
        .scalar(
            "SELECT body FROM skills WHERE skill=? AND section='reads'",
            [skill],
        )
        .optional()?
        .ok_or("this calculator is no longer saved")?;
    let policy = Policy::read_only(2, 4000, Duration::from_secs(2));
    let output = sandbox::run(db, 0, &code, policy, Some(Binding::Integer(value)))?;
    let row = cells(&output).ok_or("this calculator has no single result")?;
    Ok(deser_json::to_string(&row)?)
}
