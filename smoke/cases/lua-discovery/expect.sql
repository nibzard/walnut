SELECT count(*) FROM json_each(walnut_requests(), '$[0].body.tools[0].parameters.properties.language.enum') WHERE value = 'lua';
SELECT instr(walnut_requests()->>'$[0].body.tools[0].description', 'Lua 5.4.7') > 0;
SELECT count(*) FROM json_each(walnut_requests(), '$[0].body.input') WHERE value->>'content' LIKE '%Run embedded Lua 5.4.7 in WASM%';
SELECT body->>'call_id', body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT skill, language, code, ok FROM _skill_runs ORDER BY rowid;
