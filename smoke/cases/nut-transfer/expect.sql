SELECT json_array_length(walnut_requests()), instr(json_extract(walnut_requests(),'$[1].body.input'),'Blue comet.')>0;
