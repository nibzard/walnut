SELECT skill, section, walnut_sha256(body) FROM skills WHERE skill IN ('lua','local_files','research','team') ORDER BY skill;
