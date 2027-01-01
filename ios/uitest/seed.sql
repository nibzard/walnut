WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<260)
INSERT INTO _log(id,session,turn,kind,body,at)
SELECT 1000+i*2,'pocket',1000+i*2,'user',json_quote('Question '||(i-200)||' about the garden'),unixepoch()-90000+i*60 FROM n
UNION ALL
SELECT 1001+i*2,'pocket',1000+i*2,'end',json_object('answer',
  'Answer '||(i-200)||char(10)||char(10)||
  CASE i%4
    WHEN 0 THEN '| Plant | Water |'||char(10)||'| --- | --- |'||char(10)||'| Fern | daily |'||char(10)||'| Cactus | monthly |'
    WHEN 1 THEN replace(hex(zeroblob(5)),'00','Water the beds early, before the sun is high. ')
    WHEN 2 THEN '- Dig'||char(10)||'- Plant'||char(10)||'- Wait'
    ELSE replace(hex(zeroblob(14)),'00','A long walk past the tomatoes and the beans. ')
  END),unixepoch()-89970+i*60 FROM n;
INSERT INTO _log(id,session,turn,kind,body,at) VALUES
  (500,'summer',500,'user','"Summer plans"',unixepoch()-900000),
  (501,'summer',500,'end','{"answer":"Pack light."}',unixepoch()-899990);
INSERT INTO walnut_memory(fact) VALUES('Waters the fern on Sunday'),('Likes figs'),('Has a red bike'),('Is called Niko');
