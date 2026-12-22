// name: Quick notes
// author: Resolutefemi
// description: Save and search quick scratchpad notes from Alt+Space
// permissions: clipboard

search q {
    let notes = load("notes", []);
    let ql = q.to_lower();
    let out = [];
    if q.starts_with("note ") && q.len() > 5 {
        let text = q.sub_string(5, q.len() - 5);
        out.push(#{ title: `Save note: ${text}`, subtitle: "Quick notes scratchpad", copy: text });
    }
    for n in notes {
        if ql == "" || n.to_lower().contains(ql) {
            out.push(#{ title: n, subtitle: "Copy note", copy: n });
        }
    }
    out
}

command "Notes: Add from clipboard" {
    let text = paste();
    if text == "" { return }
    let notes = load("notes", []);
    notes.insert(0, text);
    if notes.len() > 30 { notes.truncate(30) }
    save("notes", notes);
    say("Quick notes", "Saved clipboard text to notes.");
}

command "Notes: Clear all" {
    save("notes", []);
    say("Quick notes", "Cleared all saved notes.");
}
