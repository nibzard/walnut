ATTACH DATABASE (SELECT path FROM _wasm_branches WHERE label='demo') AS b;
SELECT owner, until<=unixepoch('subsec') AS released FROM b._runs;
SELECT state FROM _wasm_branches WHERE label='demo';
