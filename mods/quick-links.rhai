// name: Quick links
// author: Resolutefemi
// description: Open GitHub, Gmail, YouTube, or WinRust directly from Alt+Space
// permissions:

search q {
    let ql = q.to_lower().trim();
    if ql == "" { return [] }
    let links = [
        #{ key: "gh", title: "GitHub", subtitle: "Open github.com", open: "https://github.com" },
        #{ key: "winrust", title: "WinRust on GitHub", subtitle: "Open HuhDept/WinRust", open: "https://github.com/HuhDept/WinRust" },
        #{ key: "yt", title: "YouTube", subtitle: "Open youtube.com", open: "https://youtube.com" },
        #{ key: "mail", title: "Gmail", subtitle: "Open mail.google.com", open: "https://mail.google.com" },
        #{ key: "cal", title: "Google Calendar", subtitle: "Open calendar.google.com", open: "https://calendar.google.com" },
    ];
    let out = [];
    for item in links {
        if item.key.contains(ql) || item.title.to_lower().contains(ql) {
            out.push(#{ title: item.title, subtitle: item.subtitle, open: item.open });
        }
    }
    out
}
