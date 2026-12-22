// name: Break reminder
// author: Resolutefemi
// description: Reminds you every 45 minutes to take a short break and rest your eyes
// permissions:

let interval_mins = setting("interval_minutes", 45);

every 1.min {
    if !load("enabled", true) { return }
    let elapsed = load("elapsed", 0) + 1;
    if elapsed >= interval_mins {
        save("elapsed", 0);
        say("Break reminder", `You have been working for ${interval_mins} minutes. Time to stretch and rest your eyes!`);
    } else {
        save("elapsed", elapsed);
    }
}

command "Break reminder: Toggle" {
    let next = !load("enabled", true);
    save("enabled", next);
    save("elapsed", 0);
    say("Break reminder", if next { "Break reminder enabled" } else { "Break reminder paused" });
}

command "Break reminder: Reset timer" {
    save("elapsed", 0);
    say("Break reminder", "Timer reset.");
}
