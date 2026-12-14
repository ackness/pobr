import { createAgent, registerTools, type AgentAction } from '@ui-sdk/react/agent';

export type AgentBridge = ReturnType<typeof createAgent>;

/** Allow non-destructive steps; any control marked data-agent-confirm requires a person. */
export function allowAgentStep(step: AgentAction): boolean {
  return !step.confirm;
}

export function initAgentBridge(): { agent: AgentBridge; unregister: () => void } {
  const agent = createAgent();
  const unregister = registerTools(agent, { allow: allowAgentStep });
  return { agent, unregister };
}
