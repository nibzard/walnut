SELECT json_extract(body,'$.output') FROM _log WHERE kind = 'result' ORDER BY id;
SELECT k FROM public;
