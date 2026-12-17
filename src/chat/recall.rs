use crate::{Result, runtime, store::Query};
use rusqlite::{Connection, params};
use std::collections::HashSet;

pub fn recall(db: &Connection, session: &str, turn: i64, text: &str) -> Result<()> {
    let recall = !session.starts_with("agent-")
        && !session.starts_with("scheduled-")
        && crate::team::cfg(db, "recall", 1)? != 0;
    let discover = crate::team::cfg(db, "skill_discovery", 1)? != 0;
    if !recall && !discover {
        return Ok(());
    }
    let words = text.to_lowercase();
    let words = if crate::team::delegated(session) {
        words.trim_start().strip_prefix("luna:").unwrap_or(&words)
    } else {
        &words
    };
    let mut terms = Vec::new();
    let mut seen = HashSet::new();
    static STOP: std::sync::LazyLock<HashSet<&str>> = std::sync::LazyLock::new(|| {
        include_str!("../../sql/terms.txt")
            .lines()
            .nth(1)
            .unwrap()
            .split_whitespace()
            .collect()
    });
    static RECENT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\b(last time|where (did we leave|were we)|catch me up|previous (chat|session)|recent work)\b").unwrap()
    });
    static PERIOD: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\b(today|yesterday|last week)\b").unwrap());
    for term in words.split(|c: char| !c.is_alphanumeric()) {
        if (3..=48).contains(&term.chars().count()) && !STOP.contains(term) && seen.insert(term) {
            terms.push(term)
        }
    }
    let earlier_terms: usize = include_str!("../../sql/terms.txt")
        .lines()
        .next()
        .unwrap()
        .parse()?;
    let mut identifiers = words
        .split(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_'))
        .filter(|s| s.contains(['-', '_']) && s.len() <= 160 && seen.insert(s))
        .collect::<Vec<_>>();
    let skills: String = if discover && (!terms.is_empty() || !identifiers.is_empty()) {
        identifiers.extend_from_slice(&terms);
        db.scalar(
            include_str!("../../sql/skills.sql"),
            params![deser_json::to_string(&identifiers)?, earlier_terms as i64],
        )?
    } else {
        "[]".into()
    };
    if !recall {
        if skills != "[]" {
            runtime::log(
                db,
                session,
                turn,
                "context",
                &format!(r#"{{"matching skills":{skills}}}"#),
            )?;
        }
        return Ok(());
    }
    let recent = RECENT.is_match(words);
    let period = PERIOD.find(words).map(|m| m.as_str());
    let search = terms
        .iter()
        .take(earlier_terms)
        .map(|s| format!("\"{s}\""))
        .collect::<Vec<_>>()
        .join(" OR ");
    let past = if let Some(period) = period {
        db.scalar::<String>(
            include_str!("../../sql/recall-period.sql"),
            params![turn, period],
        )?
    } else if recent || !terms.is_empty() {
        let condition = if recent {
            "ORDER BY u.id DESC"
        } else {
            "AND _recall MATCH ?2 ORDER BY rank,u.id DESC"
        };
        let sql=format!("SELECT json_group_array(json_array(session,turn,stamp,q,a)) FROM
        (SELECT u.session,u.turn,datetime(u.at,'unixepoch','localtime') stamp,substr(question,1,200) q,substr(answer,1,450) a
        FROM _recall JOIN _log u ON u.id=_recall.rowid JOIN _turn_roots old ON old.turn=u.id JOIN _turn_roots current ON current.turn=?3
        AND (old.path,old.device,old.inode)=(current.path,current.device,current.inode)
        WHERE u.session<>?1 AND ?2 IS NOT NULL {condition} LIMIT 3)");
        db.scalar::<String>(&sql, params![session, search, turn])?
    } else {
        "[]".into()
    };
    let context:String=db.scalar("SELECT json_patch('{}',json_object(
    'saved',nullif((SELECT json_group_array(fact) FROM (SELECT substr(fact,1,300) fact FROM walnut_memory ORDER BY id DESC LIMIT 10)),'[]')->'$',
    'past chats (session, turn, local time, question, answer; up to 3)',json(CASE WHEN ?3 THEN ?1 ELSE nullif(?1,'[]') END),
    'matching skills',json(nullif(?2,'[]')),
    'imports',json(nullif((SELECT json_group_array(json_array(table_name,substr(headings,1,500))) FROM (SELECT * FROM _inputs ORDER BY rowid DESC LIMIT 4)),'[]'))))",params![past,skills,period.is_some()])?;
    if context != "{}" {
        runtime::log(db, session, turn, "context", &context)?;
    }
    Ok(())
}
