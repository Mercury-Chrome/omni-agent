#[derive(Debug)]
pub enum AgentStep {
    Action {
        thought: String,
        command: String,
    },
    Question {
        thought: String,
        question: String,
    },
    Done {
        summary: String,
    },
    Raw(String),
}

pub fn build_initial_prompt(cwd: &str, user_task: &str) -> String {
    format!(
        r#"Tu es connecté au pont local `omni-agent` sur Linux.
Répertoire de travail courant : {cwd}

FONCTIONNEMENT DU PONT :
- Tu n'exécutes pas les commandes toi-même : dès que ta réponse contient `<omni_action>commande</omni_action>`, le programme local intercepte cette balise, exécute la commande dans `{cwd}` et te renvoie automatiquement stdout, stderr et le code de sortie entre `<balise>` et `</balise>` au tour suivant.
- N'utilise JAMAIS `<omni_question>` pour demander à l'utilisateur d'exécuter une commande ou de coller un résultat : fournis directement la commande dans `<omni_action>`.

RÈGLES STRICTES DE PROTOCOLE :
1. À chaque tour, ta réponse doit être encadrée par UNIQUEMENT l'une des trois structures XML suivantes (ne mets JAMAIS de bloc ```xml autour des balises racines) :

Option A — Exécuter une commande shell dans le répertoire courant :
<omni_thought>Courte explication de ton raisonnement en texte simple.</omni_thought>
<omni_action>commande_bash_exacte</omni_action>

Option B — Poser une question ou demander une précision à l'utilisateur (uniquement si la demande est ambiguë) :
<omni_thought>Pourquoi tu as besoin d'une précision.</omni_thought>
<omni_question>
Ta question formatée **uniquement en Markdown** (avec listes `-` ou `1.`, **gras**, *italique* et `code` si utile).
</omni_question>

Option C — La tâche demandée est terminée :
<omni_done>
### Titre de synthèse
- **Élément clé** : description avec *précision* et `valeur_ou_fichier`
1. **Étape suivante ou détail** : explication structurée
</omni_done>

2. RÈGLE DE FORMATAGE OBLIGATOIRE : Tout le contenu situé à l'intérieur de `<omni_done>` et `<omni_question>` DOIT être rédigé **exclusivement en Markdown riche** :
  - Utilise `##` ou `###` pour les titres de sections.
  - Utilise `**texte**` (gras) pour les noms de fichiers, concepts clés et valeurs importantes.
  - Utilise `*texte*` (italique) pour les notes ou nuances.
  - Utilise `- ` (puces) ou `1. ` (listes numérotées) pour structurer chaque énumération (jamais de paragraphes compacts).
  - Utilise `` `code` `` pour les commandes, chemins, variables et extensions, et ```` ```langage ```` pour les extraits de code.
3. N'invente JAMAIS le résultat d'une commande : attends toujours que le terminal te renvoie stdout, stderr et le code de sortie entre les balises <balise> et </balise>.
4. Privilégie des commandes simples, non-interactives et sûres.

<prompt>
{user_task}
</prompt>"#
    )
}

pub fn wrap_followup_prompt(user_task: &str) -> String {
    format!(
        "<prompt>\n{}\n</prompt>\n(Rappel : réponds uniquement avec <omni_thought> + <omni_action>, <omni_question> ou <omni_done>. Formate le contenu de <omni_done> et <omni_question> uniquement en Markdown : titres ###, **gras**, *italique*, puces -, listes 1., et `code`.)",
        user_task
    )
}

pub fn wrap_terminal_result(output: &str) -> String {
    format!(
        "<balise>\n{}\n</balise>\n(Rappel : réponds uniquement avec <omni_thought> + <omni_action>, <omni_question> ou <omni_done>, avec le contenu de <omni_done>/<omni_question> formaté uniquement en Markdown.)",
        output.trim()
    )
}

fn clean_inner_tags(s: &str) -> String {
    let mut out = s.to_string();
    if let Some(idx) = out.rfind("<omni_done>") {
        out = out[idx + "<omni_done>".len()..].to_string();
    }
    for tag in [
        "<omni_thought>",
        "</omni_thought>",
        "<omni_done>",
        "</omni_done>",
        "<omni_action>",
        "</omni_action>",
        "<omni_question>",
        "</omni_question>",
    ] {
        out = out.replace(tag, "");
    }
    out.trim().to_string()
}

fn extract_tag(text: &str, tag: &str) -> Option<String> {
    let open = format!("<{}>", tag);
    let close = format!("</{}>", tag);
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    Some(text[start..end].trim().to_string())
}

pub fn parse_agent_response(raw: &str) -> AgentStep {
    let thought = extract_tag(raw, "omni_thought")
        .map(|t| clean_inner_tags(&t))
        .unwrap_or_default();

    if let Some(command) = extract_tag(raw, "omni_action") {
        return AgentStep::Action {
            thought,
            command: clean_inner_tags(&command),
        };
    }
    if let Some(question) = extract_tag(raw, "omni_question") {
        return AgentStep::Question {
            thought,
            question: clean_inner_tags(&question),
        };
    }
    if let Some(summary) = extract_tag(raw, "omni_done") {
        return AgentStep::Done {
            summary: clean_inner_tags(&summary),
        };
    }

    AgentStep::Raw(raw.trim().to_string())
}