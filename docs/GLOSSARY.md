# Ponya terms

- **Project:** a named local grouping of tasks with a default working directory. It grants no permissions.
- **Task:** a user-visible unit of work with a stable identity, project, working directory and ordered turn history.
- **Turn:** one explicitly submitted instruction and its execution, from dispatch through a final result or loss of contact. A process may handle several turns.
- **Submission ID:** a local identifier shared by all attempts to process the same Send action. A deliberate new send gets a new identifier.
- **Session binding:** the recorded association between a task, its exact provider session, adapter, transport and workspace. A binding alone cannot establish that a turn is still running.
- **Session:** a conversation maintained by a provider. Resume targets the exact recorded binding.
- **Preset:** a trusted user or shipped configuration selecting an executable, supported adapter and defaults.
- **Adapter:** the integration translating a provider's protocol into Ponya operations and evidence.
- **ACP:** Agent Client Protocol, the preferred structured connection to the two initial agents.
- **Execution state:** what is known about the turn's lifecycle. A completed turn has finished responding.
- **Outcome:** evidence about the requested work, including denials, limitations and the agent's own claims.
- **Supervisor:** in v1, a read-only overview of tasks and attention needed. Conversational supervision is a future feature.
