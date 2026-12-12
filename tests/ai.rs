mod common;
use common::*;

#[test]
fn assistant_models_permissions_and_swarms() {
    let mut e = Env::new("ai");
    let mut c = Checks::new();
    let model = mock_ollama();
    e.extra.push(("EHIKO_OLLAMA".into(), model.clone()));

    c.section("permissions come first");
    e.write("p/notes.txt", "hello\n");
    e.write("p/src/login.rs", "fn check_password(p: &str) -> bool { p.len() > 8 }\n");
    e.run("al", "p", &["start", "--preset", "just-me"]);
    e.run("al", "p", &["save", "first"]);
    let o = e.run("al", "p", &["ai", "do", "greet the world"]);
    c.check("with no permissions the assistant only answers", o.contains("no permissions"), &o);
    let o = e.run("al", "p", &["ai", "allow", "edit"]);
    c.check("allowing edit also allows reading", o.contains("read project files") && o.contains("edit files"), &o);
    let o = e.run("al", "p", &["ai", "allow", "run", "cargo --version; rm -rf x"]);
    c.check("chained commands are refused", o.contains("without"), &o);

    c.section("a task lands in a new idea");
    let o = e.run("al", "p", &["ai", "do", "greet the world"]);
    c.check("the agent reads, edits and finishes", o.contains("reading notes.txt") && o.contains("editing notes.txt") && o.contains("new idea: ai/greet-the-world"), &o);
    c.check("a command it may not run is refused", o.contains("not allowed"), &o);
    c.check("your own files stay as they were", e.read("p/notes.txt") == "hello\n", &e.read("p/notes.txt"));
    let o = e.run("al", "p", &["compare", "@", "ai/greet-the-world"]);
    c.check("the idea holds the change", o.contains("hello world"), &o);
    let o = e.run("al", "p", &["ai", "allow", "run", "cargo --version"]);
    c.check("a command can be allowed", o.contains("run: cargo --version"), &o);
    let o = e.run("al", "p", &["ai", "do", "greet the world"]);
    c.check("allowed commands run on a copy", o.contains("running cargo --version") && o.contains("passed") && o.contains("ai/greet-the-world-2"), &o);
    let o = e.run("al", "p", &["ai", "permissions", "--json"]);
    c.check("permissions are readable as JSON", o.contains("\"edit\":true") && o.contains("cargo --version"), &o);

    c.section("questions use the right files");
    let o = e.run("al", "p", &["ai", "ask", "where", "is", "the", "password", "checked"]);
    c.check("ask sends relevant files when reading is allowed", o.contains("I read") && !o.contains("I read 0"), &o);
    e.run("al", "p", &["ai", "deny", "all"]);
    let o = e.run("al", "p", &["ai", "ask", "where", "is", "the", "password", "checked"]);
    c.check("without read permission no files are sent", o.trim() == "?", &o);

    c.section("swarm and review");
    e.run("al", "p", &["ai", "allow", "edit"]);
    let o = e.run("al", "p", &["ai", "swarm", "write two files", "--helpers", "2"]);
    c.check("the planner splits the task", o.contains("part 1: part A") && o.contains("part 2: part B"), &o);
    c.check("helpers work and a checker combines", o.contains("[1] writing a.txt") && o.contains("[2] writing b.txt") && o.contains("checking the combined change"), &o);
    let idea = o.lines().find_map(|l| l.split("new idea: ").nth(1)).unwrap_or("").trim().to_string();
    let o = e.run("al", "p", &["compare", "@", &idea]);
    c.check("both helpers' files are in the idea", o.contains("from helper A") && o.contains("from helper B"), &o);
    e.write("p/notes.txt", "hello there\n");
    let o = e.run("al", "p", &["ai", "review", "--models", "local,local"]);
    c.check("several models review your changes", o.contains("2 of 2 models would approve"), &o);

    c.section("other model servers");
    let o = e.run("al", "p", &["ai", "add", "studio", &format!("http://{model}"), "--kind", "openai", "--model", "coder"]);
    c.check("an OpenAI-compatible server can be added", o.contains("added studio"), &o);
    let o = e.run("al", "p", &["ai", "add", "box", "8.8.8.8:11434", "--kind", "ollama", "--model", "x"]);
    c.check("another computer needs --remote", o.contains("--remote"), &o);
    let o = e.run("al", "p", &["ai", "add", "mine", &model]);
    c.check("an Ollama server is detected", o.contains("added mine"), &o);
    let o = e.run("al", "p", &["ai", "use", "mine"]);
    c.check("you choose your model", o.contains("you now use mine"), &o);
    let o = e.run("al", "p", &["ai", "test"]);
    c.check("the chosen model answers", o.contains("answered \"ready\""), &o);
    let o = e.run("al", "p", &["ai", "--json"]);
    c.check("status lists models for the editor", o.contains("\"current\":\"mine\"") && o.contains("\"studio\""), &o);

    c.finish();
}

#[test]
fn agent_tools_mistakes_and_limits() {
    let mut e = Env::new("ai-tools");
    let mut c = Checks::new();
    e.extra.push(("EHIKO_OLLAMA".into(), mock_ollama()));
    e.write("p/notes.txt", "line one\nline two\n");
    e.write("p/old.txt", "remove me\n");
    e.write("p/crlf.txt", "a\r\nb\r\n");
    e.write("p/deep/needle.txt", "find the needle here\n");
    e.write("outside.txt", "not part of the project\n");
    e.run("al", "p", &["start", "--preset", "just-me"]);
    e.run("al", "p", &["save", "first"]);
    e.run("al", "p", &["ai", "allow", "edit"]);

    c.section("every tool, including wrong uses");
    e.write("p/notes.txt", "line one\nline two\nunsaved line\n");
    let o = e.run("al", "p", &["ai", "do", "SCRIPT:edits"]);
    c.check("an ambiguous replace is refused with a hint", o.contains("appears 3 times in notes.txt"), &o);
    c.check("new files, removals and searches work", o.contains("writing new/file.txt") && o.contains("removing old.txt") && o.contains("deep/needle.txt:1:"), &o);
    c.check("it starts from your current files, unsaved changes included", o.contains("notes.txt (3 lines)"), &o);
    c.check("unknown tools and missing fields are explained", o.contains("no tool called 'dance'") && o.contains("needs a \"tool\" field"), &o);
    c.check("listing a folder shows what it wrote", o.contains("new/file.txt"), &o);
    let idea = o.lines().find_map(|l| l.split("new idea: ").nth(1)).unwrap_or("").trim().to_string();
    c.check("the work is saved as an idea", idea.starts_with("ai/scripted-edits"), &o);
    let shown = e.run("al", "p", &["show", &idea, "crlf.txt"]);
    c.check("Windows line endings are kept when editing", shown.contains("a\r\nB\r\n"), &format!("{shown:?}"));
    let o = e.run("al", "p", &["compare", "@", &idea]);
    c.check("the idea adds, removes and keeps your unsaved line", o.contains("brand new") && o.contains("remove me") && o.contains("unsaved line"), &o);
    c.check("your files are untouched", e.exists("p/old.txt") && !e.exists("p/new/file.txt") && e.read("p/crlf.txt") == "a\r\nb\r\n", "");

    c.section("it can't leave the project");
    let o = e.run("al", "p", &["ai", "do", "SCRIPT:escape"]);
    c.check("paths outside the project are refused", o.matches("outside what the assistant may touch").count() >= 3, &o);
    c.check("nothing was written outside", !e.exists("p/.ehiko/evil") && !e.exists("evil.txt") && e.read("outside.txt") == "not part of the project\n", &o);
    c.check("no idea is made when nothing changed", !o.contains("new idea"), &o);

    c.section("weak or stuck models");
    let o = e.run("al", "p", &["ai", "do", "SCRIPT:noisy"]);
    c.check("a model that ignores the format is stopped", o.contains("didn't follow the tool format"), &o);
    let o = e.run("al", "p", &["ai", "do", "SCRIPT:loop", "--steps", "3"]);
    c.check("a model that never finishes stops at the step limit", o.contains("stopped after 3 steps"), &o);

    c.section("permissions are enforced inside the task");
    e.run("al", "p", &["ai", "deny", "edit"]);
    let o = e.run("al", "p", &["ai", "permissions"]);
    c.check("taking edit back keeps reading", o.contains("read project files") && !o.contains("edit files"), &o);
    let o = e.run("al", "p", &["ai", "do", "SCRIPT:readonly"]);
    c.check("writing without permission is refused", o.contains("permission to edit files") && !o.contains("new idea"), &o);
    c.check("reading still works", o.contains("reading notes.txt"), &o);

    c.section("commands");
    e.run("al", "p", &["ai", "allow", "run", "cargo definitely-not-a-subcommand"]);
    let o = e.run("al", "p", &["ai", "do", "SCRIPT:run\nRUN: cargo definitely-not-a-subcommand"]);
    c.check("a failing command is reported", o.contains("failed (exit code") && o.contains("RESULTS: exit code"), &o);
    let slow = format!("\"{BIN}\" relay --listen 127.0.0.1:0");
    e.run("al", "p", &["ai", "allow", "run", &slow]);
    let o = e.run("al", "p", &["ai", "do", &format!("SCRIPT:run\nRUN: {slow}"), "--run-timeout", "2s"]);
    c.check("a command that runs too long is stopped", o.contains("too slow"), &o);
    let o = e.run("al", "p", &["ai", "deny", "run", &slow]);
    c.check("one command can be taken back", !o.contains("relay") && o.contains("definitely-not-a-subcommand"), &o);
    e.run("al", "p", &["ai", "deny", "run"]);
    let o = e.run("al", "p", &["ai", "permissions", "--json"]);
    c.check("all commands can be taken back", o.contains("\"run\":[]"), &o);
    let o = e.run("al", "p", &["ai", "allow", "propose"]);
    c.check("propose turns on editing and reading too", o.contains("read project files") && o.contains("edit files") && o.contains("propose"), &o);
    let o = e.run("al", "p", &["ai", "allow", "everything"]);
    c.check("unknown permissions are refused", o.contains("isn't a permission"), &o);

    c.finish();
}

#[test]
fn model_servers_and_which_one_is_used() {
    let e = Env::new("ai-servers");
    let mut c = Checks::new();
    let ollama = mock_ollama();
    let studio = mock_model(Mock::OpenAi(Some("k1".into())));
    let broken = mock_model(Mock::Broken);
    let mut e = e;
    e.extra.push(("EHIKO_OLLAMA".into(), ollama.clone()));
    e.write("p/a.txt", "a\n");
    e.run("al", "p", &["start", "--preset", "just-me"]);
    e.run("al", "p", &["save", "first"]);

    c.section("an OpenAI-compatible server with a key");
    let url = format!("http://{studio}/v1");
    let o = e.run("al", "p", &["ai", "add", "studio", &url]);
    c.check("without the key it can't be found", o.contains("couldn't find a model server"), &o);
    let o = e.run_env("al", "p", &["ai", "add", "studio", &url, "--key-env", "STUDIO_KEY"], &[("STUDIO_KEY", "k1")]);
    c.check("with the key it's detected and its model picked", o.contains("added studio (studio-coder on this computer)"), &o);
    let o = e.run_env("al", "p", &["ai", "test", "studio"], &[("STUDIO_KEY", "k1")]);
    c.check("it answers through streamed events", o.contains("answered \"ready\""), &o);
    let o = e.run("al", "p", &["ai", "test", "studio"]);
    c.check("the key is read when needed, not stored", o.contains("401") && o.contains("wrong API key"), &o);
    let o = e.run("al", "p", &["ai", "add", "studio", &url, "--kind", "openai", "--model", "other", "--key-env", "STUDIO_KEY"]);
    c.check("adding the same name replaces it", o.contains("added studio (other on this computer)"), &o);
    let o = e.run("al", "p", &["ai", "models", "--json"]);
    c.check("the model list is readable as JSON", o.contains("\"name\":\"studio\"") && o.contains("\"name\":\"local\""), &o);

    c.section("which model is used");
    e.run("al", "p", &["ai", "use", "studio"]);
    let o = e.run("al", "p", &["ai", "--json"]);
    c.check("your choice is used", o.contains("\"current\":\"studio\""), &o);
    let o = e.run_env("al", "p", &["ai", "--json"], &[("EHIKO_MODEL", "phi3")]);
    c.check("EHIKO_MODEL wins for one command", o.contains("\"current\":\"local\"") && o.contains("\"current_model\":\"phi3\""), &o);
    let o = e.run("al", "p", &["settings", "model", "gemma2:2b"]);
    let o2 = e.run("al", "p", &["ai", "--json"]);
    c.check("settings model picks an Ollama model", o.contains("gemma2:2b") && o2.contains("\"current_model\":\"gemma2:2b\""), &format!("{o}{o2}"));
    e.run("al", "p", &["assist", "model", "llama3.2"]);
    let o = e.run("al", "p", &["ai", "--json"]);
    c.check("the older assist model command still works", o.contains("\"current_model\":\"llama3.2\""), &o);
    let o = e.run("al", "p", &["assist", "status"]);
    c.check("assist status reports the running model", o.contains("\"running\":true") && o.contains("\"label\""), &o);
    let o = e.run("al", "p", &["ai", "remove", "studio"]);
    c.check("a server can be removed", o.contains("removed studio"), &o);
    let o = e.run("al", "p", &["ai", "remove", "studio"]);
    c.check("removing it twice says so", o.contains("no model called 'studio'"), &o);

    c.section("reviews with a model that fails");
    e.run("al", "p", &["ai", "add", "broken", &broken, "--kind", "ollama", "--model", "x"]);
    e.write("p/a.txt", "a changed\n");
    let o = e.run("al", "p", &["ai", "review", "--models", "local,broken"]);
    c.check("a failing reviewer doesn't stop the others", o.contains("couldn't review") && o.contains("the model crashed") && o.contains("1 of 1 model would approve"), &o);
    let o = e.run("al", "p", &["ai", "review", "--comment"]);
    c.check("posting a review needs a proposal number", o.contains("needs a proposal number"), &o);
    let o = e.run("al", "p", &["ai", "review", "--models", "nobody-here"]);
    c.check("an unknown model name falls back to an Ollama model of that name", o.contains("would approve") || o.contains("couldn't review"), &o);

    c.section("plain mistakes");
    let o = e.run("al", "p", &["ai", "dance"]);
    c.check("unknown ai commands list the real ones", o.contains("unknown ai command") && o.contains("swarm"), &o);
    let o = e.run("al", "p", &["ai", "do"]);
    c.check("a task is required", o.contains("say what to do"), &o);
    let o = e.run("al", "p", &["ai", "ask"]);
    c.check("a question is required", o.contains("write your question"), &o);
    let o = e.run("al", "p", &["ai", "add", "local", &ollama]);
    c.check("the name local is reserved", o.contains("pick another name"), &o);
    let o = e.run("al", "p", &["ai", "add", "cloud", "https://api.example.com"]);
    c.check("cloud addresses point to a local gateway", o.contains("local gateway"), &o);
    let o = e.run("al", "p", &["ai", "share"]);
    c.check("sharing needs a team", o.contains("inside a team project"), &o);
    let o = e.run("al", ".", &["ai", "do", "x"]);
    c.check("tasks need a project", !o.contains("new idea"), &o);

    c.finish();
}
