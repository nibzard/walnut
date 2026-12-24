SELECT k, v FROM _config WHERE k='model';
SELECT value->>'$[1]', value->>'$[4].authorization' FROM json_each(walnut_routes());
