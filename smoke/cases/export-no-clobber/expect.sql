SELECT name, format, length(content) FROM _artifacts;
SELECT count(*) FROM _log WHERE kind = 'end';
