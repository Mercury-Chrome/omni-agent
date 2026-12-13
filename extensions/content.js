(() => {
  if (window.__omniAgentLoaded) return;
  window.__omniAgentLoaded = true;

  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

  function findPromptInput() {
    return (
      document.querySelector('rich-textarea div[contenteditable="true"]') ||
      document.querySelector('div[contenteditable="true"][aria-label*="Gemini"]') ||
      document.querySelector('div[contenteditable="true"][role="textbox"]')
    );
  }

  function findSendButton() {
    return (
      document.querySelector('button[aria-label*="Send"]') ||
      document.querySelector('button[aria-label*="Envoyer"]') ||
      document.querySelector('button.send-button')
    );
  }

  function isGenerating() {
    const stopBtn =
      document.querySelector('button[aria-label*="Stop"]') ||
      document.querySelector('button[aria-label*="Arrêter"]') ||
      document.querySelector('button[aria-label*="Interrompre"]');
    return Boolean(stopBtn && stopBtn.offsetParent !== null);
  }

  function renderList(listNode, ordered, depth) {
    const indent = "  ".repeat(depth);
    const startAttr = parseInt(listNode.getAttribute("start") || "1", 10);
    let currentNum = Number.isNaN(startAttr) ? 1 : startAttr;

    const items = Array.from(listNode.children).filter(
      (el) => el.tagName && el.tagName.toLowerCase() === "li"
    );

    return items
      .map((li) => {
        const valAttr = li.getAttribute("value");
        if (ordered && valAttr !== null && !Number.isNaN(parseInt(valAttr, 10))) {
          currentNum = parseInt(valAttr, 10);
        }

        const prefix = ordered ? `${currentNum}. ` : "- ";
        if (ordered) currentNum += 1;

        const textParts = [];
        const subLists = [];

        for (const child of li.childNodes) {
          const childTag =
            child.nodeType === Node.ELEMENT_NODE ? child.tagName.toLowerCase() : "";
          if (childTag === "ul") {
            subLists.push(renderList(child, false, depth + 1));
          } else if (childTag === "ol") {
            subLists.push(renderList(child, true, depth + 1));
          } else {
            textParts.push(domToMarkdown(child, depth));
          }
        }

        const lineText = textParts.join("").replace(/\s*\n+\s*/g, " ").trim();
        const head = `${indent}${prefix}${lineText}`;
        return subLists.length > 0 ? `${head}\n${subLists.join("\n")}` : head;
      })
      .join("\n");
  }

  function domToMarkdown(node, depth = 0) {
    if (!node) return "";

    if (node.nodeType === Node.TEXT_NODE) {
      return (node.nodeValue || "").replace(/\u00a0/g, " ");
    }

    if (node.nodeType !== Node.ELEMENT_NODE) {
      return "";
    }

    const tag = node.tagName.toLowerCase();

    if (
      tag === "button" ||
      tag === "mat-icon" ||
      tag === "svg" ||
      node.classList.contains("code-block-decoration")
    ) {
      return "";
    }

    if (node.shadowRoot) {
      return Array.from(node.shadowRoot.childNodes)
        .map((c) => domToMarkdown(c, depth))
        .join("");
    }

    if (tag.startsWith("omni_")) {
      const inner = Array.from(node.childNodes)
        .map((c) => domToMarkdown(c, depth))
        .join("")
        .trim();
      return `\n<${tag}>\n${inner}\n</${tag}>\n`;
    }

    if (tag === "pre") {
      const codeEl = node.querySelector("code") || node;
      let lang = "";
      for (const cls of codeEl.classList || []) {
        if (cls.startsWith("language-")) {
          lang = cls.slice("language-".length);
          break;
        }
      }
      const codeText = (codeEl.textContent || "").replace(/\u00a0/g, " ").replace(/\n+$/, "");
      return `\n\`\`\`${lang}\n${codeText}\n\`\`\`\n`;
    }

    if (tag === "code") {
      const raw = (node.textContent || "").replace(/\u00a0/g, " ");
      return raw.includes("`") ? `\`\`${raw}\`\`` : `\`${raw}\``;
    }

    if (tag === "br") {
      return "\n";
    }

    if (tag === "ul") {
      return `\n${renderList(node, false, depth)}\n`;
    }

    if (tag === "ol") {
      return `\n${renderList(node, true, depth)}\n`;
    }

    const childrenMd = Array.from(node.childNodes)
      .map((c) => domToMarkdown(c, depth))
      .join("");

    switch (tag) {
      case "strong":
      case "b": {
        const t = childrenMd.trim();
        return t ? `**${t}**` : "";
      }
      case "em":
      case "i": {
        const t = childrenMd.trim();
        return t ? `*${t}*` : "";
      }
      case "span": {
        const fw = node.style?.fontWeight || "";
        const fs = node.style?.fontStyle || "";
        let out = childrenMd;
        if ((fw === "bold" || parseInt(fw, 10) >= 600) && out.trim()) {
          out = `**${out.trim()}**`;
        }
        if (fs === "italic" && out.trim()) {
          out = `*${out.trim()}*`;
        }
        return out;
      }
      case "h1":
        return `\n# ${childrenMd.trim()}\n`;
      case "h2":
        return `\n## ${childrenMd.trim()}\n`;
      case "h3":
      case "h4":
        return `\n### ${childrenMd.trim()}\n`;
      case "blockquote": {
        const quoted = childrenMd
          .trim()
          .split("\n")
          .map((l) => `> ${l}`)
          .join("\n");
        return `\n${quoted}\n`;
      }
      case "p":
      case "div":
        return `\n${childrenMd.trim()}\n`;
      default:
        return childrenMd;
    }
  }

  function extractLatestResponseText() {
    const responses = document.querySelectorAll("model-response");
    let target = null;

    if (responses.length > 0) {
      const lastResp = responses[responses.length - 1];
      target =
        lastResp.querySelector("message-content .markdown-main-panel") ||
        lastResp.querySelector("message-content") ||
        lastResp.querySelector(".markdown-main-panel") ||
        lastResp;
    } else {
      const fallback = document.querySelectorAll("message-content, .markdown");
      if (fallback.length > 0) target = fallback[fallback.length - 1];
    }

    if (!target) return "";

    const md = domToMarkdown(target, 0)
      .replace(/\u00a0/g, " ")
      .replace(/[ \t]+\n/g, "\n")
      .replace(/\n{3,}/g, "\n\n")
      .trim();

    if (md.length > 0) return md;
    return (target.innerText || target.textContent || "").trim();
  }

  async function injectAndSubmit(text) {
    const input = findPromptInput();
    if (!input) {
      throw new Error("Zone de saisie Gemini introuvable (vérifie que tu es connecté).");
    }

    input.focus();

    const selection = window.getSelection();
    const range = document.createRange();
    range.selectNodeContents(input);
    selection.removeAllRanges();
    selection.addRange(range);
    document.execCommand("delete", false, null);

    const lines = text.replace(/\r\n/g, "\n").split("\n");
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].length > 0) {
        document.execCommand("insertText", false, lines[i]);
      }
      if (i < lines.length - 1) {
        document.execCommand("insertLineBreak", false, null);
      }
    }

    if (!input.textContent || input.textContent.trim().length === 0) {
      input.innerText = text;
    }

    input.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText" }));
    await sleep(400);

    const sendBtn = findSendButton();
    if (sendBtn && !sendBtn.disabled && sendBtn.getAttribute("aria-disabled") !== "true") {
      sendBtn.click();
    } else {
      throw new Error("Le bouton d'envoi Gemini est resté désactivé (le texte n'a pas été reconnu par le champ).");
    }
  }

  async function waitForCompletion(previousText, timeoutMs = 120000) {
    const start = Date.now();

    while (Date.now() - start < 15000) {
      if (isGenerating()) break;
      const current = extractLatestResponseText();
      if (current && current !== previousText) break;
      await sleep(200);
    }

    let lastSnapshot = "";
    let stableSince = null;

    while (Date.now() - start < timeoutMs) {
      await sleep(300);

      if (isGenerating()) {
        stableSince = null;
        continue;
      }

      const currentText = extractLatestResponseText();
      if (!currentText || currentText === previousText) {
        stableSince = null;
        continue;
      }

      if (currentText === lastSnapshot) {
        if (!stableSince) {
          stableSince = Date.now();
        } else if (Date.now() - stableSince >= 800) {
          return currentText;
        }
      } else {
        lastSnapshot = currentText;
        stableSince = Date.now();
      }
    }

    throw new Error("Délai dépassé (timeout) en attendant la fin de la réponse de Gemini.");
  }

  chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
    if (message.type !== "EXECUTE_PROMPT") return false;

    (async () => {
      try {
        const previousText = extractLatestResponseText();
        await injectAndSubmit(message.text);
        const replyText = await waitForCompletion(previousText);

        sendResponse({
          type: "response",
          id: message.id ?? null,
          text: replyText
        });
      } catch (err) {
        sendResponse({
          type: "error",
          id: message.id ?? null,
          message: err.message
        });
      }
    })();

    return true;
  });
})();