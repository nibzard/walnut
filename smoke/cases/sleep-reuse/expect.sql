SELECT turn,body->>'output' FROM _log WHERE kind='result' ORDER BY id;
SELECT skill,template,checks,retired FROM _specializations;
SELECT skill,value,ok FROM _skill_runs JOIN _skill_inputs USING(turn,call_id) ORDER BY turn;
