// name: Focus badge
// author: Resolutefemi
// description: Shows or hides a Focus moon badge on the top bar with a hotkey or command
// permissions:

widget "Focus" 5.sec {
    if load("focus_badge", false) { "🌙 Focus" } else { "" }
}

command "Focus badge: Toggle" {
    let next = !load("focus_badge", false);
    save("focus_badge", next);
    say("Focus badge", if next { "Focus badge shown on the bar" } else { "Focus badge hidden" });
}

hotkey "Win+Alt+F" {
    let next = !load("focus_badge", false);
    save("focus_badge", next);
}
