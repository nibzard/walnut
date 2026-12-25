SELECT turn,body->>'output' FROM _log WHERE kind='result' AND session<>'past' ORDER BY id;
SELECT skill,input,ok FROM _skill_runs JOIN _bindings USING(turn,call_id) ORDER BY turn;
