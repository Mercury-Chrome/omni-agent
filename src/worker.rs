use crate::ai::{AiAdapterFactory, AiProvider, IncomingMessage};
use crate::prompt::{
    build_initial_prompt, parse_agent_response, wrap_followup_prompt, wrap_terminal_result,
    AgentStep,
};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender};
use tungstenite::{accept, Message, WebSocket};

#[derive(Debug)]
pub enum UiToWorker {
    UserPrompt(String),
    ConfirmAction(bool),
    Quit,
}

#[derive(Debug)]
pub enum WorkerToUi {
    Status(String, bool),
    Busy(bool, String),
    Thought(String),
    ActionRequest { command: String },
    CommandOutput { command: String, output: String, success: bool },
    Question(String),
    Done(String),
    AssistantText(String),
    Error(String),
}

fn run_shell_command(cmd: &str) -> (String, bool) {
    match Command::new("bash").arg("-c").arg(cmd).output() {
        Ok(output) => {
            let success = output.status.success();
            let code = output.status.code().unwrap_or(-1);
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);

            let formatted = format!(
                "Code de sortie : {}\nSTDOUT :\n{}\nSTDERR :\n{}",
                code,
                if stdout.trim().is_empty() { "(vide)" } else { stdout.trim() },
                if stderr.trim().is_empty() { "(vide)" } else { stderr.trim() }
            );
            (formatted, success)
        }
        Err(e) => (format!("Erreur système : {}", e), false),
    }
}

fn send_and_wait_reply(
    ws: &mut WebSocket<TcpStream>,
    turn_id: u64,
    payload_text: String,
    adapter: &dyn crate::ai::AiAdapter,
) -> Result<String, String> {
    let outgoing = adapter.format_prompt(turn_id, payload_text);
    let json = serde_json::to_string(&outgoing).map_err(|e| e.to_string())?;

    ws.send(Message::Text(json.into()))
        .map_err(|e| format!("Échec d'envoi WebSocket : {}", e))?;

    loop {
        let msg = ws
            .read()
            .map_err(|e| format!("Connexion WebSocket perdue : {}", e))?;

        if let Message::Text(txt) = msg {
            let parsed: IncomingMessage = match serde_json::from_str(&txt) {
                Ok(m) => m,
                Err(_) => continue,
            };

            if let Some(resp_id) = parsed.id {
                if resp_id != turn_id {
                    continue;
                }
            }

            match parsed.msg_type.as_str() {
                "response" => return Ok(parsed.text.unwrap_or_default()),
                "error" => {
                    return Err(parsed
                        .message
                        .unwrap_or_else(|| "Erreur inconnue de l'extension".to_string()));
                }
                _ => {}
            }
        }
    }
}

pub fn run_worker(cwd: String, rx: Receiver<UiToWorker>, tx: Sender<WorkerToUi>) {
    let adapter = AiAdapterFactory::create(AiProvider::Gemini);

    let listener = match TcpListener::bind("127.0.0.1:9001") {
        Ok(l) => l,
        Err(e) => {
            let _ = tx.send(WorkerToUi::Error(format!(
                "Port 127.0.0.1:9001 indisponible : {}",
                e
            )));
            return;
        }
    };

    let _ = tx.send(WorkerToUi::Status(
        "Ouverture de Chromium et attente de l'extension...".to_string(),
        false,
    ));

    let _ = Command::new("chromium")
        .arg("--new-tab")
        .arg(adapter.url())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();

    let (stream, _) = match listener.accept() {
        Ok(s) => s,
        Err(e) => {
            let _ = tx.send(WorkerToUi::Error(format!("Échec TCP : {}", e)));
            return;
        }
    };

    let mut ws = match accept(stream) {
        Ok(w) => w,
        Err(e) => {
            let _ = tx.send(WorkerToUi::Error(format!("Échec handshake WS : {}", e)));
            return;
        }
    };

    loop {
        let Ok(msg) = ws.read() else {
            let _ = tx.send(WorkerToUi::Error("Flux WS fermé avant hello".to_string()));
            return;
        };
        if let Message::Text(txt) = msg {
            if let Ok(parsed) = serde_json::from_str::<IncomingMessage>(&txt) {
                if parsed.msg_type == "hello" {
                    let browser = parsed.browser.unwrap_or_else(|| "chromium".to_string());
                    let _ = tx.send(WorkerToUi::Status(
                        format!("Connecté ({})", browser),
                        true,
                    ));
                    break;
                }
            }
        }
    }

    let mut turn_id: u64 = 1;
    let mut is_first_prompt = true;

    while let Ok(event) = rx.recv() {
        let user_input = match event {
            UiToWorker::Quit => break,
            UiToWorker::UserPrompt(text) => text,
            UiToWorker::ConfirmAction(_) => continue,
        };

        let mut next_message = if is_first_prompt {
            is_first_prompt = false;
            build_initial_prompt(&cwd, &user_input)
        } else {
            wrap_followup_prompt(&user_input)
        };

        loop {
            let _ = tx.send(WorkerToUi::Busy(
                true,
                format!("{} réfléchit...", adapter.name()),
            ));

            let reply = match send_and_wait_reply(&mut ws, turn_id, next_message, adapter.as_ref()) {
                Ok(r) => {
                    let _ = tx.send(WorkerToUi::Busy(false, String::new()));
                    r
                }
                Err(err) => {
                    let _ = tx.send(WorkerToUi::Busy(false, String::new()));
                    let _ = tx.send(WorkerToUi::Error(err));
                    break;
                }
            };
            turn_id += 1;

            match parse_agent_response(&reply) {
                AgentStep::Action { thought, command } => {
                    if !thought.is_empty() {
                        let _ = tx.send(WorkerToUi::Thought(thought));
                    }
                    let _ = tx.send(WorkerToUi::ActionRequest {
                        command: command.clone(),
                    });

                    match rx.recv() {
                        Ok(UiToWorker::ConfirmAction(true)) => {
                            let _ = tx.send(WorkerToUi::Busy(
                                true,
                                format!("Exécution : {}", command),
                            ));
                            let (output, success) = run_shell_command(&command);
                            let _ = tx.send(WorkerToUi::Busy(false, String::new()));
                            let _ = tx.send(WorkerToUi::CommandOutput {
                                command,
                                output: output.clone(),
                                success,
                            });
                            next_message = wrap_terminal_result(&output);
                        }
                        Ok(UiToWorker::ConfirmAction(false)) => {
                            next_message = "L'utilisateur a refusé d'exécuter cette commande. Propose une alternative ou termine.".to_string();
                        }
                        _ => return,
                    }
                }
                AgentStep::Question { thought, question } => {
                    if !thought.is_empty() {
                        let _ = tx.send(WorkerToUi::Thought(thought));
                    }
                    let _ = tx.send(WorkerToUi::Question(question));

                    match rx.recv() {
                        Ok(UiToWorker::UserPrompt(answer)) => {
                            next_message = wrap_followup_prompt(&answer);
                        }
                        _ => return,
                    }
                }
                AgentStep::Done { summary } => {
                    let _ = tx.send(WorkerToUi::Done(summary));
                    break;
                }
                AgentStep::Raw(text) => {
                    let _ = tx.send(WorkerToUi::AssistantText(text));
                    break;
                }
            }
        }
    }
}