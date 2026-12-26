// Runs the user's own, installed `claude` through Anthropic's Agent SDK for Inkwell (docs/ai-claude.md). It decides
// nothing: Inkwell finds and checks the program, makes the environment, writes
// the private mcp.json, and keeps the gate, the cards and the tools. One helper serves every open document.
//
// One JSON object per line. In:
//   {op: "start", chat, program, args, cwd, env, mcp, system, model?, effort?, resume?, autocompact?}
//   {op: "send", chat, message}   a user message or a control_request: "initialize" (is it up, and on whose account?)
//                                 or "interrupt"
//   {op: "close", chat}
// Out: {chat, message}: what `claude` said, as the SDK hands it on, and the helper's own {type: "__started__", pid},
//   {type: "__stderr__", text} and, as the last one, {type: "__closed__", why}.
import { type Options, type SDKUserMessage, query } from "@anthropic-ai/claude-agent-sdk";
import { type ChildProcess, spawn } from "node:child_process";
import { createInterface } from "node:readline";

type Start = {
  chat: string;
  program: string;
  args: string[];
  cwd: string;
  env: Record<string, string>;
  mcp: string;
  system: string;
  model?: string;
  effort?: Options["effort"];
  resume?: string;
  autocompact?: string;
};

const chats = new Map<string, Chat>();

class Chat {
  private waiting: SDKUserMessage[] = [];
  private wake = () => {};
  private child?: ChildProcess;
  readonly query;

  constructor(private readonly start: Start) {
    // The file, not the `mcpServers` option: that one needs claude 2.1.326 or puts the token on the command line.
    const flags: Record<string, string | null> = { "disable-slash-commands": null, "mcp-config": start.mcp };
    if (start.autocompact) flags.autocompact = start.autocompact;
    this.query = query({
      prompt: this.turns(),
      // Never `sessionStore` here: with it the SDK copies the user's Claude login file.
      options: {
        pathToClaudeCodeExecutable: start.program,
        spawnClaudeCodeProcess: ({ args, cwd, env, signal }) => {
          const child = spawn(start.program, [...start.args, ...args], { cwd, env, signal, stdio: "pipe", windowsHide: true });
          child.stderr.on("data", (d) => this.out({ type: "__stderr__", text: String(d) }));
          this.out({ type: "__started__", pid: child.pid });
          return (this.child = child);
        },
        cwd: start.cwd,
        env: start.env, // Inkwell's allowlist, not process.env: the SDK writes to that one
        tools: [],
        allowedTools: ["mcp__inkwell__*"],
        canUseTool: async () => ({ behavior: "deny", message: "Only Inkwell's own tools can be used here." }),
        settingSources: [],
        strictMcpConfig: true,
        extraArgs: flags,
        includePartialMessages: true,
        systemPrompt: start.system,
        title: "Inkwell", // or a second request, with the question and its excerpts, asks the model for one
        model: start.model,
        effort: start.effort,
        resume: start.resume,
      },
    });
  }

  private async *turns() {
    for (;;) {
      while (this.waiting.length) yield this.waiting.shift()!;
      await new Promise<void>((r) => (this.wake = r));
    }
  }

  private out(message: unknown) {
    process.stdout.write(JSON.stringify({ chat: this.start.chat, message }) + "\n");
  }

  send(message: any) {
    if (message.request?.subtype === "initialize") {
      // the same answer `claude` itself gives (one that fails to start says so in `run`)
      this.query.initializationResult().then(
        ({ account }) => this.out({ type: "control_response", response: { response: { account } } }),
        () => {},
      );
      return;
    }
    if (message.type === "control_request") {
      this.query.interrupt().catch(() => {});
      return;
    }
    this.waiting.push({ ...message, parent_tool_use_id: null });
    this.wake();
  }

  close() {
    this.child?.kill(); // at once; the SDK would first wait for it to end by itself
    this.query.close();
  }

  /** Hands on everything until `claude` ends. */
  async run() {
    let why = "";
    try {
      for await (const m of this.query) this.out(m);
    } catch (e) {
      why = String((e as Error)?.message ?? e);
    }
    this.close();
    chats.delete(this.start.chat);
    this.out({ type: "__closed__", why });
  }
}

createInterface({ input: process.stdin })
  .on("line", (line) => {
    const m = JSON.parse(line);
    if (m.op === "start") {
      const c = new Chat(m);
      chats.set(m.chat, c);
      void c.run();
    } else if (m.op === "send") {
      chats.get(m.chat)?.send(m.message);
    } else if (m.op === "close") {
      chats.get(m.chat)?.close();
    }
  })
  .on("close", () => {
    for (const c of chats.values()) c.close();
    process.exit(0);
  });
