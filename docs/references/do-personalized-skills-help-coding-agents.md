---
title: "Do Personalized Skills Help Coding Agents? An Empirical Study of Developer Interaction Traces"
source: "https://arxiv.org/html/2608.10319v3"
author:
  - "[[Shuyan Huang]]"
  - "[[Kai Du]]"
  - "[[Andrew Lan]]"
published: 2026-10-28
created: 2026-12-05
tags:
  - "clippings"
---

- Shuyan Huang, UMass Amherst, <shuang@umass.edu>
- Kai Du, OpenRefinery.ai, <kai@openrefinery.ai>
- Andrew Lan, UMass Amherst, <andrewlan@umass.edu>

## Abstract

As human developers increasingly collaborate with large language model (LLM)-powered coding agents, adapting to individual developer preferences, potentially via agent skills, may offer way to reduce repeated guidance and improve collaboration efficiency. However, existing approaches primarily focus on building skills for each task rather for each human developer. In this work, we propose a framework that combines rule-based bootstrapping with LLM-based refinement to distill developer-specific skills from their interactions with coding agents. We further develop an interactive replay framework with an LLM-based developer simulator for evaluation. We conduct experiments on a collection of replayable real-world developer-agent interaction sessions.
We find that overall, task-specific skills are the most effective; However, personalized skills become more effective when developer preferences are manifested with enough frequency, especially when developers work on tasks that are highly related. These findings provide empirical insights suggest that i) broadly transferable procedural knowledge can be more robust than developer-specific preference signals and ii) effective personalization requires mining from rich user preference signals.

## 1 Introduction

Large language model (LLM)-based agents have rapidly evolved from code-completion tools into interactive systems for solving complex software engineering (SWE) tasks, such as navigating repositories and iteratively repairing failed solutions (Yang et al., 2024; Jimenez et al., 2024; Wang et al., 2025). As developers collaborate with these agents, they often have distinct expectations regarding how code changes should be implemented (Baumann et al., 2026). In practice, these preferences are often implicit at first and emerge across repeated interactions with the agent on multiple tasks (Zhao et al., 2025; Baumann et al., 2026). An agent capable of inferring developer preferences from observed interaction trajectories has the potential to adapt its behavior, improving the efficiency of developer-agent collaboration (Wu et al., 2024; Liang et al., 2026b).
For example, a developer may consistently prefer minimal, localized changes over broad refactoring, even when this preference is not explicitly stated in every task. An agent can proactively incorporate these preferences into its thinking and implementation processes when solving subsequent tasks, thereby reducing the need for developers to repeatedly specify the same preferences and provide similar feedback across tasks.

![Refer to caption](https://arxiv.org/html/2608.10319v3/illustraction.png)

Figure 1: Illustration of how recurring developer preferences are distilled from developer–agent interaction traces into personalized skills and applied to guide coding agents on new tasks.

Agent skills have recently emerged as a promising mechanism for retaining and transferring experience, by packaging reusable procedural knowledge as structured instructions for LLM-based agents (Han et al., 2026; Xu and Yan, 2026). Current methods distill and optimize the skills from execution trajectories to improve coding-agent performance without updating the underlying model parameters (Ni et al., 2026; Yang et al., 2026a; Wang et al., 2026). These approaches primarily distill domain- or task-specific knowledge to improve agent performance at a specific task. However, in practice, each human developer may work on a diverse collection of tasks that may not have significant overlap with that of other developers. It remains unexplored whether a task-independent, yet developer-specific natural-language skill distilled from a developer’s interactions with the coding agent can generalize across their tasks.

To bridge this gap, we investigate whether we can learn personalized agent skills that capture transferable developer-specific preferences rather than task-specific behaviors. As illustrated in Figure 1, recurring feedback across a developer’s tasks can reveal stable implementation preferences, which can be distilled into reusable guidance and applied to new tasks. However, generating effective personalized skills and evaluating them present two main challenges. First, a developer’s observed interaction traces contain a mixture of transferable preferences, task-specific requirements, and one-off corrections, making it challenging to distinguish reusable preferences from task-specific behavior.
Moreover, these preferences are often conveyed implicitly through feedback on specific implementation rather than explicit instructions, requiring us to infer the underlying preferences from implicit signals. Second, fairly evaluating personalized skills depends on comparing different skills under identical interaction conditions. This evaluation requires us to faithfully reconstruct the original developer-agent interaction session while isolating the effect of the injected skill. Thus, we investigate the following core research question:

> *Can we distill personalized skills from a subset of a developer’s interactions with coding agents, and do they improve task success and reduce pushback on held-out tasks from the same developer?*

![Refer to caption](https://arxiv.org/html/2608.10319v3/overview.png)

Figure 2: Overview of the personalized skill generation and interactive session replay framework.

### Contributions

We propose a framework for generating personalized skills from individual developers’ interaction *traces* with coding agents in sessions. For skill construction, we adopt a two-stage procedure: First, we construct a bootstrap skill using predefined rules that organize common preference dimensions into an initial structured skill. Second, we use an “evolution-set” of traces to refine the skill based on the developer’s interactions with the coding agent, distilling transferable developer-specific preferences by adding, revising, or removing instructions according to the available evidence. At inference time, the generated skills are incorporated into the agent’s prompt to guide its behavior without modifying any LLM parameters. For reproducible replay, we summarize the developer’s requests from each target session into a concise task summary.
Conditioned on the summary, an LLM-based developer simulator progressively reveals requirements and provides feedback after each coding-agent response. We conduct experiments on a subset of SWE-Chat Baumann et al. (2026), using 206 real-world developer–agent interaction sessions from 13 developers, with two skill generators and four coding-agent executors. Results show that the effectiveness of personalized skills varies substantially across generator–executor pairings, with limited evidence of improvement in task success or reductions in developer follow-ups.
Further comparison across different skill variants reveals that generic skills distilled across developers achieve the highest average task-completion score and significantly outperform the no-skill baseline, whereas personalized skills are only beneficial when historical interactions contain multiple sessions relevant to the target task.

We state up front that our exploratory work is limited by the amount of data: most publicly available human-AI collaborative coding datasets only contain session traces but not required task files. However, our work requires sessions that can be replayed locally and verifiably, which significantly reduces the amount of available data.

## 2 Methodology

Figure 2 illustrates the overall framework. We partition each developer’s coding-agent sessions into an evolution set and a held-out test set. We first construct personalized skills using rule-based bootstrapping and evidence-grounded refinement, then assess their effectiveness via interactive session replay with a trajectory-conditioned developer simulator across different skill conditions and generator–executor pairings.

### 2.1 Problem Formulation

Following prior work, we define a skill $`S`$ as a human-readable SKILL.md document that encodes reusable, natural-language guidance for a coding agent at inference time, without modifying its underlying model parameters (Ni et al., 2026; Yang et al., 2026a). In this work, a personalized skill captures the recurring preferences and expectations of a particular developer rather than task-specific experience. Formally, let $`\mathcal{U}`$ denote a set of developers. Each developer $`u\in\mathcal{U}`$ is associated with a set of coding-agent sessions $`\mathcal{D}_{u}=\{d_{u,1},\ldots,d_{u,n_{u}}\}`$, where $`n_{u}`$ denotes the number of sessions associated with developer $`u`$. We split $`\mathcal{D}_{u}`$ into an evolution set $`\mathcal{D}_{u}^{\mathrm{evolve}}`$ and a disjoint, held-out test set $`\mathcal{D}_{u}^{\mathrm{test}}`$.
We use $`\mathcal{D}_{u}^{\mathrm{evolve}}`$ to construct the personalized skill and reserve $`\mathcal{D}_{u}^{\mathrm{test}}`$ for generalization evaluation. Specifically, given the evolution sessions of developer $`u`$, we construct a personalized skill $`S_{u}^{*}=\mathcal{G}(\mathcal{D}_{u}^{\mathrm{evolve}})`$, where $`\mathcal{G}`$ denotes the personalized skill-generation procedure.

We evaluate personalized skills on task success when the coding agent has access to these skills on tasks in the held-out test set.

### 2.2 Personalized Skill Generation

Our process for personalized skill generation consists of two stages. We first generate a task-independent bootstrap skill from the evolution sessions, which consists of a series of instructions, and then refine it using evidence from the original trajectories:

|     |     |     |
| --- | --- | --- |
|     |     |     |

``` math
S_{u}^{0}=\mathcal{B}\left(\mathcal{D}_{u}^{\mathrm{evolve}}\right),\qquad S_{u}^{*}=\mathcal{R}\left(S_{u}^{0},\mathcal{D}_{u}^{\mathrm{evolve}}\right).
``` |  |

Here, $`\mathcal{B}`$ denotes bootstrap construction and $`\mathcal{R}`$ denotes evidence-grounded refinement, including adding, revising, or removing instructions, which we detail below.

#### Bootstrap skill generation.

To provide a stable initialization point and reduce skill content drift during subsequent refinement, we first construct a task-independent bootstrap skill $`S_{u}^{0}`$ from the developer’s evolution sessions $`\mathcal{D}_{u}^{\mathrm{evolve}}`$ using a deterministic, rule-based generator. The generator extracts all developer turns in $`\mathcal{D}_{u}^{\mathrm{evolve}}`$ and applies lightweight pattern-matching rules to identify communication style, work preferences, follow-up and correction behavior, and, when explicitly indicated, validation and commit preferences. The generator also selects a small set of representative developer turns to illustrate interaction style. These elements are assembled into a structured SKILL.md file containing sections for scope, communication, work style, follow-up handling, validation, and representative interaction examples.

#### Evidence-grounded refinement.

To improve the reliability of the bootstrap skill and reduce overgeneralization, we next provide the bootstrap skill and the corresponding evolution sessions to an LLM-based refiner. Inspired by prior approaches that distill reusable behavioral guidance from interaction traces and iteratively refine persistent instructions based on observed evidence (Ni et al., 2026; Yang et al., 2026a; Wang et al., 2026), we adopt an evidence-grounded refinement process to improve the bootstrap skill. Unlike the bootstrap stage, which prioritizes coverage, the refinement stage prioritizes evidence-based validation and generalizability. The refiner treats the evolution sessions $`\mathcal{D}_{u}^{\mathrm{evolve}}`$ as the primary source of evidence and the bootstrap skill as an initial set of candidate rules.
It verifies each candidate rule against the evolution-set traces, retaining, revising, or removing existing rules, meanwhile adding recurring preferences missed during bootstrap generation. To reduce overfitting, the refiner retains a rule only when it is supported by at least two independent developer turns from different evolution sessions. The refinement stage focuses primarily on communication style, work style, and follow-up handling while avoiding assumptions about programming languages, frameworks, interfaces, or task types. The resulting skill guides the agent’s behavior without overriding the active developer request or the current task details. Accordingly, it must not introduce new task requirements, prescribe environment-specific commands, or justify implementing less than the developer requested.
The final output is a compact, task-independent SKILL.md file intended to generalize to unseen sessions from the same developer.

### 2.3 Interactive Session Replay

Faithful evaluation of personalized skills requires the coding agent to use them on a developer’s tasks. However, a recorded developer-agent session cannot be replayed verbatim, since the agent, armed with new skills, may follow a different trajectory from the agent in the original interaction. Therefore, using the original developer follow-up messages at each turn does not lead to a faithful representation of human behavior. Following prior work (Wu et al., 2026), we replay each held-out test session with an LLM-based developer simulator. The simulator draws on the original developer’s task specifications but decides when and how to follow up based on the current session’s trajectory. We detail components of our replay setup below.

#### Task summary construction.

For each held-out test session $`d\in\mathcal{D}_{u}^{\mathrm{test}}`$, we generate a task summary from all developer-authored messages in the original session. The summary captures the developer’s general goal and the requirements explicitly stated during the interaction. It gives the developer simulator a complete account of the developer’s stated requirements while enabling the evaluated agent to discover later requirements through subsequent interaction. Since the summary is extracted from developer messages only, it excludes the original agent’s reasoning, actions, and implementation choices. Only the developer simulator receives the task summary, whereas the coding agent receives the original, ground-truth first-turn developer request and encounters later requirements through interactive session replay.

#### Trajectory-conditioned developer simulation.

After each agent response, the developer simulator receives the task summary and the current conversation with the agent. The simulator reviews the agent’s latest response and determines whether it has addressed the developer’s explicit requests. It then takes one of two actions: issue a focused follow-up for the most important unresolved requirement or return No further requests. For each follow-up, the simulator refers to what the evaluated agent has said or done and focuses on any remaining gaps. This setup keeps the interaction faithful to the current trajectory without changing the scope of the recorded session.

### 2.4 Skill-Conditioned Replay

For each held-out test session $`d\in\mathcal{D}_{u}^{\mathrm{test}}`$, we replay the reconstructed interaction under each skill condition. The coding agent receives the corresponding skill before the developer’s original first-turn request. The skill is kept unchanged throughout the entire interactive replay session.

## 3 Experimental Setup

In this section, we conduct experiments to evaluate the effectiveness of our personalized skill generation framework using the proposed replay evaluation setup.

### 3.1 Dataset

Since this work focuses on developer-agent interaction, we evaluate the effectiveness of personalized skills on SWE-chat (Baumann et al., 2026), which contains 8,866 public command line (CLI) interface coding-agent sessions collected through Entire.io from public GitHub repositories between January and June 2026. To enable fully reproducible and verifiable replay, we remove sessions with incomplete interactions, inaccessible or unrecoverable repository states, private dependencies, missing files, or no substantive code edits. For each remaining session, we reconstruct the codebase as it existed before the agent began the task by checking out the parent of the commit containing the agent’s final code changes, and create an isolated worktree for execution and validation.
We also exclude answer-only, read-only, empty-tool and review-only sessions, and retain only developers with at least three valid tasks. After this filtering, the dataset contains *only 206 sessions from 13 developers*. For each developer, we randomly split the sessions into an 80% evolution set and a 20% held-out test set to evaluate generalization to unseen tasks from the same developer, resulting in 164 evolution sessions and 42 test sessions. Because this split is random rather than chronological, our evaluation measures cross-task generalization to held-out sessions, assuming that developer preferences are static and do not change over time. The distribution of task categories in the dataset is shown in Figure 3. This set covers a diverse range of SWE tasks, such as code review and targeted fixes (28.6%), feature implementation (20.9%) and testing/build/DevOps (15.0%).

![Refer to caption](https://arxiv.org/html/2608.10319v3/task_distribution.svg)

Figure 3: Distribution of task categories in our replayable SWE-chat subset.

|  |  |  |  |  |
|----|----|----|----|----|
| Coding-agent Executor |  Condition | Score $`\uparrow`$ |  Follow-up Rate $`\downarrow`$ | Win/Tie/Loss |
| Skill Generator: GPT-5.6 Sol-low |  |  |  |  |
|  |  (A) No skill | $`65.27_{\pm 1.94}`$ |  $`24.76\%`$ $`(52/210)`$ | – |
| GPT-5.6 Sol-low |  (B) Personalized skill | $`67.64_{\pm 2.71}`$ |  $`30.95\%`$ $`(65/210)`$ | $`51.90/7.62/40.48\%`$ $`(109/16/85)`$ |
|  |  (A) No skill | $`68.59_{\pm 4.39}`$ |  $`27.62\%`$ $`(58/210)`$ | – |
| GPT-5.6 Sol-high |  (B) Personalized skill | $`66.71_{\pm 7.34}`$ |  $`25.71\%`$ $`(54/210)`$ | $`47.62/7.62/44.76\%`$ $`(100/16/94)`$ |
|  |  (A) No skill | $`70.22_{\pm 1.33}`$ |  $`26.19\%`$ $`(55/210)`$ | – |
| GPT-5.6 Sol-max |  (B) Personalized skill | $`72.04_{\pm 2.18}`$^(\*) |  $`29.05\%`$ $`(61/210)`$ | $`53.33/11.43/35.24\%`$ $`(112/24/74)`$ |
|  |  (A) No skill | $`65.40_{\pm 3.35}`$ |  $`32.38\%`$ $`(68/210)`$ | – |
| GPT-6 Astra-medium |  (B) Personalized skill | $`65.59_{\pm 4.34}`$ |  $`37.14\%`$ $`(78/210)`$ | $`47.62/12.86/39.52\%`$ $`(100/27/83)`$ |
| Skill Generator: GPT-6 Astra-medium |  |  |  |  |
|  |  (A) No skill | $`63.26_{\pm 1.15}`$ |  $`13.81\%`$ $`(29/210)`$ | – |
| GPT-5.6 Sol-low |  (B) Personalized skill | $`63.07_{\pm 0.62}`$ |  $`12.38\%`$ $`(26/210)`$ | $`48.10/9.52/42.38\%`$ $`(101/20/89)`$ |
|  |  (A) No skill | $`63.14_{\pm 4.08}`$ |  $`10.95\%`$ $`(23/210)`$ | – |
| GPT-5.6 Sol-high |  (B) Personalized skill | $`66.41_{\pm 5.90}`$ |  $`11.43\%`$ $`(24/210)`$ | $`55.24/10.95/33.81\%`$ $`(116/23/71)`$ |
|  |  (A) No skill | $`71.43_{\pm 2.82}`$ |  $`30.48\%`$ $`(64/210)`$ | – |
| GPT-5.6 Sol-max |  (B) Personalized skill | $`72.33_{\pm 3.62}`$ |  $`25.71\%`$ $`(54/210)`$ | $`47.14/7.14/45.71\%`$ $`(99/15/96)`$ |
|  |  (A) No skill | $`64.95_{\pm 2.94}`$ |  $`35.71\%`$ $`(75/210)`$ | – |
| GPT-6 Astra-medium |  (B) Personalized skill | $`65.91_{\pm 3.47}`$ |  $`28.10\%`$ $`(59/210)`$ | $`52.38/11.90/35.71\%`$ $`(110/25/75)`$ |

Table 1: Coding agent task success performance comparison across different agent models and skill generators. We report mean and standard deviation of the task success score. Follow-up Rate denotes the percentage of replay instances in which the simulated developer issues at least one non-terminal follow-up after the initial request, with multiple follow-ups in the same replay counted once. Win/Tie/Loss denotes the percentage of paired replay instances in which the personalized-skill condition scores higher than, equal to, or lower than the no-skill baseline, respectively. ^(\*)$`p<.05`$ in a two-sided paired $`t`$-test over the five seed means against the no-skill baseline.

### 3.2 Experimental Setup

We implement skill generation and interactive replay with Codex CLI¹¹ 1 [https://github.com/openai/codex](https://github.com/openai/codex). We evaluate personalized skills across two skill generators (GPT-5.6 Sol-low and GPT-6 Astra-medium) and four coding-agent executors (GPT-5.6 Sol-low, Sol-high, Sol-max, and GPT-6 Astra-medium). We further compare four skill conditions using GPT-5.6 Sol-low for both skill generation and execution. To ensure a fair comparison, we keep the simulator, scorer, prompts, and replay settings fixed within each configuration. Each held-out task starts from the same repository commit in an isolated worktree and is limited to six developer–agent turns. Appendix F provides all prompts.

We consider four conditions: (A) no skill, (B) the target developer’s personalized skill, (C) a personalized skill from another random developer and (D) a generic skill pooled across all developers. For Condition D, the generic skill is generated from the pooled evolution sessions of all developers, including those of the target developer. All other components including the repository state, initial request, task summary, developer simulator, and agent configuration, remain the same across all experimental conditions. After each replay, we collect the interaction trajectory, code changes, and validation evidence, and assess task completion using Claude Opus 5.5 Max²² 2 [https://www.anthropic.com/claude-opus-5-5](https://www.anthropic.com/claude-opus-5-5) as an LLM judge, following the SWE-chat 100-point scoring rubric (Baumann et al., 2026).
We repeat the experiment using five random seeds for the within-developer data split to reduce sensitivity to data partitions and improve the statistical robustness.

### 3.3 Quantitative Results

#### Personalized-skill effectiveness depends on the generator–executor pairing.

Table 1 compares personalized skills across two skill generators and four coding-agent executors. Personalized skills outperform the no-skill baseline in six of the eight configurations, but the improvements vary substantially across model pairings. For example, with the GPT-5.6 Sol-high executor, skills generated by GPT-5.6 Sol-low yield a decrease in average score ($`-1.88`$), whereas skills generated by GPT-6 Astra-medium yield an improvement ($`+3.27`$). Only one of the eight comparisons reaches statistical significance (GPT-5.6 Sol-max with GPT-5.6 Sol-low-generated skills, $`p=.031`$). These findings suggest that personalized-skill effectiveness depends heavily on the generator–executor pairing rather than consistently improving coding-agent performance.

| Condition | Score $`\uparrow`$ |  Follow-up Rate $`\downarrow`$ | Win/Tie/Loss |
|----|----|----|----|
| \(A\) No skill | $`65.27_{\pm 1.94}`$ |  $`24.76\%`$ $`(52/210)`$ | – |
| (B) Personalized skill | $`67.64_{\pm 2.71}`$ |  $`30.95\%`$ $`(65/210)`$ | $`51.90/7.62/40.48\%`$ $`(109/16/85)`$ |
| \(C\) Random developer skill | $`67.75_{\pm 3.68}`$ |  $`27.62\%`$ $`(58/210)`$ | $`50.95/10.48/38.57\%`$ $`(107/22/81)`$ |
| (D) Generic skill | $`\mathbf{68.38_{\pm 1.72}}`$^(\*) |  $`30.00\%`$ $`(63/210)`$ | $`\mathbf{55.71/7.62/36.67\%}`$ $`(117/16/77)`$ |

Table 2: Task success comparison across all skill conditions. (A) uses no skill; (B) uses a developer’s personalized skill; (C) uses the personalized skill of another random developer; (D) uses one generic skill pooled from all developers’ training sessions; Best results are shown in bold. ^(\*)$`p<.05`$ in a two-sided paired $`t`$-test over the five seed means against Condition A.

#### Personalized-skill effectiveness depends on the generator–executor pairing.

Table 1 compares personalized skills across two skill generators and four coding-agent executors. Personalized skills achieve higher average task-completion scores than the no-skill baseline in six of the eight configurations, but their effectiveness varies substantially across model pairings. For example, with the GPT-5.6 Sol-high executor, skills generated by GPT-5.6 Sol-low yield a decrease in average score (-1.88), whereas those generated by GPT-6 Astra-medium achieve an improvement (+3.27). However, only one of the eight comparisons reaches statistical significance (GPT-5.6 Sol-max with GPT-5.6 Sol-low-generated skills, $`p=.031`$). These findings suggest that personalized-skill effectiveness depends heavily on the generator–executor pairing rather than consistently improving coding-agent performance.

#### Generic skills yield the strongest and most reliable gains.

Table 2 compares the no-skill baseline with three skill conditions under the primary generator–executor configuration. The generic skill achieves the highest task-completion score (68.38), the largest improvement over the no-skill baseline (+3.11), and a win rate of 55.71%. This improvement is statistically significant (paired $`t`$-test, $`p=.003`$), whereas the personalized skill yields a smaller, non-significant gain (+2.37, $`p=.084`$).

In contrast, a skill generated for another developer (67.75) performs similarly to the target developer’s personalized skill (67.64), providing limited evidence of a developer-specific advantage. Furthermore, neither the other-developer skill ($`p=.838`$) nor the generic skill ($`p=.392`$) differs significantly from the personalized skill in direct paired $`t`$-tests. And the generic skill increases the follow-up rate from 24.76% to 30.00%, suggesting that its benefits lie primarily in improving task completion rather than reducing developer pushback.

## 4 Detailed Analysis

We further examine the impact of relevant evolution sessions, evaluate the grounding of personalized skills through human evaluation, and assess the developer simulator. We also conduct ablation studies on skill generation to assess their individual contributions. Additional analyses of interaction behavior, skill content, and developer-level variation are provided in Appendices C, D, and E, respectively.

### 4.1 Impact of Relevant Evolution Sessions

| Relevant Sessions | Num. | $`\mathbf{B-A}`$ | $`\mathbf{B-C}`$ | $`\mathbf{B-D}`$ |
|-------------------|------|------------------|------------------|------------------|
| 0                 | 3    | $`-6.33`$        | $`+15.00`$       | $`-8.00`$        |
| 1–2               | 16   | $`0.00`$         | $`-1.38`$        | $`-3.81`$        |
| 3–5               | 11   | $`+0.10`$        | $`+0.20`$        | $`-7.20`$        |
| $`\geq 6`$        | 12   | $`+10.17`$       | $`+8.92`$        | $`+5.67`$        |

Table 3: Performance of relevant evolution sessions. A: no skill; B: personalized skill; C: random developer skill; D: generic skill.

We examine whether the number of relevant evolution sessions affects personalized skill effectiveness. For each of the 42 held-out tasks in one random seed, we identify semantically related evolution sessions from the same developer and group tasks into four bins (0, 1–2, 3–5, and $`\geq 6`$ relevant sessions). As reported in Table 3, the effectiveness of the personalized skill varies with the amount of relevant evolution sessions. When at least six relevant sessions are available, the personalized skill substantially outperforms both the no-skill baseline ($`B-A=+10.17`$) and the random developer skill ($`B-C=+8.92`$), and even surpasses the generic skill ($`B-D=5.67`$).
In contrast, when fewer than six relevant sessions are available, the personalized skill shows little or no advantage over either the no-skill baseline or the random developer skill, while the generic skill performs better in all three groups. This result suggests that personalized skills become effective only when a developer’s evolution set contains a sufficient number of examples that are relevant to held-out evaluation tasks. Therefore, it is possible that as larger-scale, replayable and verifiable developer-agent interaction data becomes available, the potential of personalized skills can be fully realized.

### 4.2 Human Evaluation

| Label                 | Score | Ann. 1     | Ann. 2     |
|-----------------------|-------|------------|------------|
| Contradicted          | 1     | 0 (0.0%)   | 1 (1.1%)   |
| Insufficient evidence | 2     | 11 (12.1%) | 11 (12.1%) |
| Weakly supported      | 3     | 7 (7.7%)   | 22 (24.2%) |
| Supported             | 4     | 73 (80.2%) | 57 (62.6%) |
| Pearson’s $`r`$       |       | 0.565      |            |

Table 4: Human evaluation results of personalized skill claims ($`n=91`$). Entries report count (percentage).

To assess whether personalized skills faithfully capture developer preferences, we conduct a claim-level human evaluation of 10 personalized skills comprising 95 claims. We recruit two computer science PhD students independently assess each claim against the corresponding developer’s evolution-set interactions. We provide further details on skill sampling and annotation procedures in Appendix 4.2. We exclude four non-behavioral or generic claims, leaving 91 claims for analysis. As shown in Table 4, the annotators rate 87.9% and 86.8% of claims as supported or weakly supported, respectively, with moderate agreement (Pearson’s $`r=0.565`$). These findings suggest that most extracted claims reflect developers’ observed behavior, although such alignment does not necessarily improve performance on held-out tasks.

### 4.3 Effectiveness of Developer Simulator

We also examine the authenticity of the proposed human developer simulator. We compare simulated follow-ups with real developer messages. Each pair of messages is classified by an LLM-as-a-judge evaluator according to a predefined semantic-matching rubric. We define three match levels. An *exact match* indicates that the simulated follow-up has all requirements in the real developer follow-up, allowing minor differences in wording or the consolidation of multiple turns. A *partial match* indicates that the two follow-ups share at least one requirement, but the simulated follow-up omits or introduces other requirements. A *mismatch* indicates that the two follow-ups contain different requirements with no substantive overlap with the human follow-up. Across five seeds, 171 of the 210 replay instances contained substantive follow-ups from both the real developer and the simulator.
As shown in Figure 4, among these instances, 59.65% were exact matches, 29.82% were partial matches, and 10.53% were mismatches. Thus, 89.47% were at least partially semantically consistent with real developer messages. This rate ranges from 86.96% to 92.50% across the four experimental conditions, suggesting that our replay simulator generally captures the requirements expressed by developers across different skill conditions.

![Refer to caption](https://arxiv.org/html/2608.10319v3/simulator_consistency.svg)

Figure 4: Semantic consistency between real developer messages and simulator-generated follow-ups. A: no skill; B: personalized skill; C: random developer skill; D: generic skill.

### 4.4 Ablation Studies

Table 5 examines the effects of LLM-based refinement and in generic skill generation and how including sessions from a developer helps task success for them. LLM-based refinement provides only marginal improvement over rule-based bootstrapping (67.64 vs. 67.49, $`p=0.886`$), suggesting limited additional benefit from evidence-grounded refinement. Similarly, excluding the target developer’s evolution sessions from generic skill generation yields nearly identical performance (68.37 vs. 68.38, $`p=0.990`$), suggesting that generic skills benefit primarily from broadly transferable guidance rather than developer-specific information.

|                                      |                      |
|--------------------------------------|----------------------|
|  Condition                           | Score $`\uparrow`$   |
| Effect of LLM-based refinement       |                      |
|  (E) Rule-based bootstrap            | $`67.49_{\pm 3.00}`$ |
|  (B) Personalized skill              | $`67.64_{\pm 2.71}`$ |
| Effect of target-developer inclusion |                      |
|  (F) Leave-one-out generic           | $`68.37_{\pm 1.88}`$ |
|  (D) Generic skill                   | $`68.38_{\pm 1.72}`$ |

Table 5: Ablation study of LLM-based refinement and target-developer inclusion in generic skill generation.

## 5 Conclusions and Future Work

In this paper, we investigated whether personalized skills distilled from evolution-set developer-agent interactions can improve coding-agent performance on held-out tasks. Experimental results showed limited benefits from developer-specific personalization: personalized skills yielded small and inconsistent gains, while a generic skill pooled across developers provided the largest and most consistent improvement. Further analyses suggested that personalization is more effective when human developers have repeated tasks and their preferences are manifested often enough. We also used a human evaluation to verify the faithfulness of the skill distillation process. Overall, our findings suggest that while skills can improve coding agents, benefits arise primarily from reusable guidance shared across developers rather than from personalization.

As more real-world human-AI interaction datasets become available, there are promising avenues for future work. First, one can examine whether longer evolution-set traces, with extensive follow-up after the first turn, support more reliable personalization. Second, one can investigate other methods for integrating skills into coding agents instead of including them as part of the prompt. Since tasks we analyzed are GitHub-related work, we do not formulate skills as reusable Python functions, but that should be studied in tasks where they are applicable. Third, one can explore more adaptive mechanisms for skill utilization, such as retrieving task-relevant guidance from a repository of skills mined across developers and tasks. Combining it with a small set of developer-specific preferences may be the most effective setting for a new task.

## Limitations

Our work has several limitations. First, our study uses a small, highly filtered subset of SWE-chat, comprising 206 replayable sessions from 13 developers. Filtering for repository reconstruction and validation improves experimental control but may bias the sample toward particular developers, repositories, and task types, limiting generalizability. The limited interaction histories per developer also constrain the identification of stable, transferable preferences. Second, our interactive replay framework approximates real developer–agent collaboration. The LLM-based developer simulator may not faithfully reproduce human responses to novel agent trajectories, while task summarization, skill generation, and LLM-based scoring may introduce model-dependent biases. Simulated follow-up rates therefore do not directly measure real-world collaboration efficiency.
Additionally, reconstructed repositories may lack historical dependencies or external services, and LLM-based evaluation cannot fully replace executable tests or human assessment. Finally, our findings are limited to natural-language skills injected into agent prompts and may not generalize to other personalization mechanisms, such as retrieval-based memory or online adaptation.

## Ethical Considerations

Developer interaction traces may contain identifying information, proprietary context, credentials, communication patterns, or other sensitive content, even when associated repositories are public. Distilling personalized skills from these traces may concentrate sensitive information into persistent profiles. Inferred developer preferences may be inaccurate, outdated, or based on insufficient evidence. Applying them automatically risks reinforcing incorrect assumptions, overriding current developer instructions, or creating unequal performance across users with different amounts of interaction history. Therefore, personalized guidance should remain subordinate to explicit user requests and be transparent, inspectable, and correctable by developers. Such profiles should not be used for employee surveillance, performance evaluation, or other consequential decisions.
Furthermore, simulated developer feedback and LLM-based scoring may reflect model biases and should not be treated as direct evidence of human satisfaction. Finally, replaying coding sessions involves executing model-generated commands and repository code, requiring isolated, least-privilege environments without production credentials or access to sensitive systems.

## AI Assistance Disclosure

We used ChatGPT to assist with refining the manuscript’s language and clarity.

## References

- Alzubi et al. (2026) S. Alzubi, N. Provenzano, J. Bingham, W. Chen, and T. Vu EvoSkill: automated skill discovery for multi-agent systems. arXiv preprint arXiv:2603.02766. Cited by: §A.2.
- Baumann et al. (2026) J. Baumann, V. Padmakumar, X. Li, J. Yang, D. Yang, and S. Koyejo SWE-chat: coding agent interactions from real users in the wild. arXiv preprint arXiv:2604.20779. Cited by: §A.1, §1, §1, §3.1, §3.2.
- Belikova et al. (2026) J. Belikova, R. Parchiev, E. Egorov, G. Davydenko, G. Gusev, A. Savchenko, and M. Makarenko Managing Procedural Memory in LLM Agents: control, adaptation, and evaluation. arXiv preprint arXiv:2606.23127. Cited by: §A.2.
- Chen et al. (2026) X. Chen, R. Wang, Z. Tu, and L. Bo AdaMem: learning what to remember for personalized long-horizon LLM Agents. arXiv preprint arXiv:2606.21144. Cited by: §A.3.
- Cho et al. (2026) H. Cho, R. Kang, and Y. Kim SkillRet: a large-scale benchmark for skill retrieval in LLM agents. arXiv preprint arXiv:2605.05726. Cited by: §A.2.
- Han et al. (2026) T. Han, Y. Zhang, W. Song, C. Fang, Z. Chen, Y. Sun, and L. Hu SWE-Skills-Bench: do agent skills actually help in real-world software engineering?. arXiv preprint arXiv:2603.15401. Cited by: §1.
- Jiang et al. (2026) Y. Jiang, D. Li, H. Deng, B. Ma, X. Wang, Q. Wang, and G. Yu SoK: agentic skills–beyond tool use in LLM Agents. arXiv preprint arXiv:2602.20867. Cited by: §A.2.
- Jimenez et al. (2024) C. E. Jimenez, J. Yang, A. Wettig, S. Yao, K. Pei, O. Press, and K. Narasimhan SWE-bench: can language models resolve real-world GitHub issues?. In International Conference on Learning Representations, Vol. 2024, pp. 54107–54157. Cited by: §A.1, §1.
- Li et al. (2026) X. Li, Y. Liu, W. Chen, B. You, Z. Di, Y. He, S. Zheng, K. W. Choe, J. Sun, S. Wang, et al. SkillsBench: benchmarking how well agent skills work across diverse tasks. arXiv preprint arXiv:2602.12670. Cited by: §A.2.
- Liang et al. (2026a) K. Liang, J. Kruk, S. Qian, X. Yang, S. Bi, Y. Yao, S. Nie, M. Zhang, L. Liu, J. Fernández Fisac, S. Zhou, and S. Hosseini Learning personalized agents from human feedback. arXiv preprint arXiv:2602.16173. Cited by: §A.3.
- Liang et al. (2026b) K. Liang, J. Kruk, S. Qian, X. Yang, S. Bi, Y. Yao, S. Nie, M. Zhang, L. Liu, J. F. Fisac, et al. Learning personalized agents from human feedback. arXiv preprint arXiv:2602.16173. Cited by: §1.
- Liu et al. (2026) X. Liu, X. Luo, L. Li, G. Huang, J. Liu, and H. Qiao SkillForge: forging domain-specific, self-evolving agent skills in cloud technical support. arXiv preprint arXiv:2604.08618. Cited by: §A.2.
- Ni et al. (2026) J. Ni, Y. Liu, X. Liu, Y. Sun, M. Zhou, P. Cheng, D. Wang, E. Zhao, X. Jiang, and G. Jiang Trace2Skill: distill trajectory-local lessons into transferable agent skills. arXiv preprint arXiv:2603.25158. Cited by: §A.2, §1, §2.1, §2.2.
- Qiu et al. (2026) L. Qiu, Z. Gao, J. Chen, Y. Ye, W. Huang, X. Xue, W. Qiu, and S. Tang AutoRefine: from trajectories to reusable expertise for continual LLM Agent refinement. arXiv preprint arXiv:2601.22758. Cited by: §A.3.
- Raghavendra et al. (2026) M. Raghavendra, A. Gunjal, A. Sabharwal, and Y. He SWE-INTERACT: reimagining SWE benchmarks as user-driven long-horizon coding sessions. arXiv preprint arXiv:2606.30573. Cited by: §A.1.
- Shen et al. (2026) S. Shen, W. Cheng, M. Ma, A. Turcan, M. J. Zhang, and J. Ma SkillFoundry: building self-evolving agent skill libraries from heterogeneous scientific resources. arXiv preprint arXiv:2604.03964. Cited by: §A.2.
- Shukla et al. (2026) T. Shukla, K. Feng, L. Wang, M. Rostami, and A. Zhang Hedwig: dynamic autonomy for coding agents under local oversight. In Proceedings of the ACM Conference on AI and Agentic Systems, pp. 1293–1299. Cited by: §A.3.
- Tang et al. (2026) N. Tang, C. Chen, Z. Fang, G. Xu, M. Dhakal, Y. Shi, C. McMillan, Y. Huang, and T. J. Li Programming by Chat: a large-scale behavioral analysis of 11,579 real-world AI-assisted IDE sessions. arXiv preprint arXiv:2604.00436. Cited by: §A.1.
- Wang et al. (2026) H. Wang, Y. Lan, B. Cao, L. Lin, and J. Chen SkillGrad: optimizing agent skills like gradient descent. arXiv preprint arXiv:2605.27760. Cited by: §A.2, §1, §2.2.
- Wang et al. (2025) X. Wang, B. Li, Y. Song, F. F. Xu, X. Tang, M. Zhuge, J. Pan, Y. Song, B. Li, J. Singh, et al. OpenHands: an open platform for AI software developers as generalist agents. In International Conference on Learning Representations, Vol. 2025, pp. 65882–65919. Cited by: §A.1, §1.
- Westhäußer et al. (2025) R. Westhäußer, W. Minker, and S. Zepf Enabling personalized long-term interactions in LLM-based agents through persistent memory and user profiles. arXiv preprint arXiv:2510.07925. Cited by: §A.3.
- Wu et al. (2024) D. Wu, H. Wang, W. Yu, Y. Zhang, K. Chang, and D. Yu Longmemeval: benchmarking chat assistants on long-term interactive memory. arXiv preprint arXiv:2410.10813. Cited by: §1.
- Wu et al. (2026) Y. Wu, Z. Zhao, S. Li, H. H. Lee, J. Zhu, S. Wu, T. Yu, S. Li, L. Zhang, X. Fan, and S. Li SWE-Together: evaluating coding agents in interactive user sessions. arXiv preprint arXiv:2606.29957. Cited by: §A.1, §2.3.
- Xu and Yan (2026) R. Xu and Y. Yan Agent skills for large language models: architecture, acquisition, security, and the path forward. arXiv preprint arXiv:2602.12430. Cited by: §A.2, §1.
- Xu et al. (2026) Y. Xu, Q. Chen, Z. Ma, D. Liu, W. Wang, X. Wang, L. Xiong, and W. Wang Toward personalized LLM-powered agents: foundations, evaluation, and future directions. arXiv preprint arXiv:2602.22680. Cited by: §A.3.
- Yang et al. (2024) J. Yang, C. E. Jimenez, A. Wettig, K. Lieret, S. Yao, K. R. Narasimhan, and O. Press SWE-agent: agent-computer interfaces enable automated software engineering. In The Thirty-eighth Annual Conference on Neural Information Processing Systems, Cited by: §A.1, §1.
- Yang et al. (2026a) Y. Yang, Z. Gong, W. Huang, Q. Yang, Z. Zhou, Z. Huang, Y. Li, X. Gao, Q. Dai, B. Liu, et al. SkillOpt: executive strategy for self-evolving agent skills. arXiv preprint arXiv:2605.23904. Cited by: §A.2, §1, §2.1, §2.2.
- Yang et al. (2026b) Y. Yang, J. Li, Q. Pan, B. Zhan, Y. Cai, L. Du, J. Zhou, K. Chen, Q. Chen, X. Li, et al. AutoSkill: experience-driven lifelong learning via skill self-evolution. arXiv preprint arXiv:2603.01145. Cited by: §A.3.
- Zhao et al. (2025) S. Zhao, M. Hong, Y. Liu, D. Hazarika, and K. Lin Do llms recognize your preferences? evaluating personalized preference following in llms. In International Conference on Learning Representations, Vol. 2025, pp. 15888–15931. Cited by: §1.
- Zhao et al. (2026) X. Zhao, Z. Tan, V. Tadiparthi, N. Agarwal, K. Lee, E. M. Pari, H. N. Mahjoub, and T. Chen Generative skill composition for LLM Agents. arXiv preprint arXiv:2606.32025. Cited by: §A.2.
- Zhou et al. (2025) X. Zhou, V. Chen, Z. Z. Wang, G. Neubig, M. Sap, and X. Wang ToM-SWE: user mental modeling for software engineering agents. arXiv preprint arXiv:2510.21903. Cited by: §A.3.
- Zhou et al. (2026) Y. Zhou, K. Guo, H. Zhuang, X. Wang, Y. Huang, Z. Liang, P. Chen, T. Gao, N. Moniz, N. V. Chawla, et al. Getting better at working with you: compiling user corrections into runtime enforcement for coding agents. arXiv preprint arXiv:2606.13174. Cited by: §A.3.

## Appendix A Related Work

### A.1 Interactive Coding Agents

As LLM-based agents have demonstrated increasing capability in solving complex SWE tasks, many studies have developed benchmarks that provide agents with task specifications and evaluate the resulting repository state (Jimenez et al., 2024; Yang et al., 2024; Wang et al., 2025). Most recent work has moved toward more realistic interactive settings (Tang et al., 2026). For example, SWE-chat collects real coding-agent sessions from open-source development environments, providing an empirical understanding of how AI agents perform in real developer workflows (Baumann et al., 2026). Based on SWE-chat, SWE-Together reconstructs verifiable multi-turn tasks and user feedback from the collected sessions, enabling the evaluation of both final task correctness and the amount of user guidance required during interaction (Wu et al., 2026).
SWE-Interact transforms existing single-turn SWE benchmarks into interactive tasks in which a simulated user progressively reveals requirements and provides feedback during execution, evaluating whether agents can discover user intent, adapt to evolving requirements, and build on their own prior work (Raghavendra et al., 2026). Whereas these studies focus on within-session interaction and adaptation, we investigate cross-session adaptation by examining whether experience from a developer’s evolution-set sessions can guide agent behavior on held-out tasks.

### A.2 Agent Skills and Skill Evolution

Agent Skills encode reusable procedural knowledge in structured packages of instructions, code, and supporting resources (Xu and Yan, 2026; Jiang et al., 2026; Li et al., 2026; Cho et al., 2026; Zhao et al., 2026). Since skills reside outside the model parameters, they provide a lightweight mechanism for adapting agent behavior without parameter updates. Recent work has explored automatically deriving and improving skills from agents’ prior execution experience (Alzubi et al., 2026; Liu et al., 2026; Shen et al., 2026). For example, Trace2Skill uses inductive reasoning over agent experience to consolidate multiple execution trajectories into a unified skill directory (Ni et al., 2026). SkillOpt iteratively refines natural-language skill documents using rollout feedback and validation-gated edits (Yang et al., 2026a).
SkillGrad formulates skill improvement as gradient-descent-like optimization, converting trajectory-level diagnoses into textual gradients that guide structured skill revisions (Wang et al., 2026). Some studies further suggests that skills learned from narrow experience may become overly specialized, whereas skills distilled from more diverse traces can transfer more reliably (Belikova et al., 2026). These methods primarily aim to extract generalizable knowledge that improves performance across tasks within a domain or benchmark. In contrast, we generate skills from an individual developer’s evolution-set interaction traces, focusing on recurring user-specific preferences and expectations rather than broadly applicable task-solving procedures.

|  |  |  |  |  |
|----|----|----|----|----|
|  Metric |  A |  B |  C |  D |
| Interaction and computation |  |  |  |  |
|  Agent turns |  1.29 |  1.37 |  1.33 |  1.35 |
|  Unresolved-requirement follow-ups |  0.29 |  0.37 |  0.33 |  0.35 |
|  Command/tool calls |  8.47 |  9.46 |  8.69 |  8.98 |
|  Agent tokens |  442,096 |  597,120 |  521,219 |  643,578 |
|  Execution time (s) |  91.76 |  106.16 |  99.62 |  104.57 |
| Code changes |  |  |  |  |
|  Files changed |  1.65 |  2.22 |  1.79 |  1.99 |
|  Patch churn |  29.08 |  37.11 |  32.32 |  37.98 |
| Testing and validation |  |  |  |  |
|  Test command groups |  0.56 |  0.97 |  0.86 |  0.93 |
|  Validation command groups |  1.77 |  2.23 |  2.06 |  2.16 |
|  Runs reporting successful validation $`\uparrow`$ |  43.1% |  58.9% |  54.1% |  57.4% |

Table 6: Interaction and execution metrics under the four skill conditions. Values are averaged across evaluated replays. A: no skill; B: personalized skill; C: random developer skill; D: generic skill.

### A.3 Personalized LLM Agents

Previous work has personalized LLM-based agents using user profiles, persistent memory, and feedback from past interactions (Xu et al., 2026; Westhäußer et al., 2025; Liang et al., 2026a; Qiu et al., 2026). These systems typically summarize user information, retrieve relevant preferences during inference, and update stored memories as new feedback become available. AdaMem further studies what information should be retained over long interaction histories (Chen et al., 2026). Personalization has also recently attracted attention in SWE agents. For example, ToM-SWE employs a user-modeling agent to infer developer goals, constraints, and preferences from instructions and interaction history and store them in persistent memory (Zhou et al., 2025). Hedwig learns behavioral guidelines from developer interactions across sessions to adjust the autonomy of coding agents (Shukla et al., 2026).
TRACE converts user corrections into persistent, developer-specific rules that can be enforced on future tasks (Zhou et al., 2026). AutoSkill identifies recurring preferences and requirements from dialogue histories and encodes them as reusable skills for future interactions (Yang et al., 2026b). Unlike these approaches, our work focuses on learning task-independent personalized skills from developers’ evolution-set interaction traces and systematically evaluates whether such skills generalize to held-out tasks from the same developer.

## Appendix B Details of Human Evaluation

We sample 10 personalized skills generated using GPT-6 Astra-medium, selecting two skills from each of five random seeds, with each pair representing different developers. We decompose these skills into 95 rule-level claims. We recruit two computer science PhD students who regularly use coding agents to independently evaluate each claim using the corresponding developer’s anonymized evolution-set interactions. Neither annotator has access to held-out sessions or evaluation results.

We ask annotators to classify each claim as supported, weakly supported, insufficient evidence, contradicted, or not behavioral or generic. We exclude four claims that either annotator labels as not behavioral or generic, since these claims fall outside the ordinal support scale. The remaining 91 claims form the basis of our analysis. The annotators’ ratings differ by at most one support level for 96.7% of these claims.

## Appendix C Interaction and Execution Behavior

We further investigate how the skill conditions affect the agent’s interaction and execution behavior. As shown in Table 6, a skill generally leads to more extensive execution rather than reducing interaction effort. Compared to the no-skill baseline, all three skill conditions produce more agent turns, follow-ups, generated tokens, tool calls, code changes, and validation attempts. More specifically, personalized skills do marginally increase the task-completion score from 65.02 to 65.99, but at the cost of increasing the average number of tool calls from 8.47 to 9.46 and execution time from 91.76 to 106.16 seconds. It changes more files and produces greater patch churn, while the number of unresolved requirement follow-ups increases from 0.29 to 0.37. Thus, personalized skills do not reduce the amount of interaction or computation required to complete a task.
Nevertheless, skills lead to more systematic validation. Conditioned on the personalized skills, the average number of test command groups increases from 0.56 to 0.97 and the proportion of runs reporting successful validation rises from 43.1% to 58.9%. The random developer and generic skills show similar trends. The generic skill achieves the highest task-completion score, but also uses the most tokens and produces the greatest patch churn. These results suggest that skills primarily encourage more extensive implementation and validation rather than improving execution efficiency.

## Appendix D Skill Content Analysis

|                                   |                |           |
|-----------------------------------|----------------|-----------|
|  Skill property                   |  Personalized  |  Generic  |
| Skill size and length             |                |           |
|  Rules per skill                  |  14.15         |  25.00    |
|  Words per rule                   |  16.70         |  15.32    |
|  Rule words per skill             |  236.38        |  383.00   |
| Rule-category distribution        |                |           |
|  Communication rules              |  23.4%         |  20.0%    |
|  Workflow rules                   |  30.4%         |  28.0%    |
|  Validation rules                 |  10.3%         |  12.0%    |
|  Follow-up rules                  |  28.3%         |  24.0%    |
|  Commit rules                     |  7.6%          |  16.0%    |
| Similarity and specificity        |                |           |
|  Similarity to generic skill      |  0.517         |  1.000    |
|  Similarity between developers    |  0.443         |  –        |
|  Unique developer-specific rules  |  64.7%         |  –        |

Table 7: Content statistics of the personalized and generic skills. The personalized results are averaged across the skills of 13 developers.

We also compare the 13 personalized skills for each developer and the generic skill across all developers to better understand why the generic skill consistently outperforms personalized skills. As listed in Table 7, the generic skill contains substantially more rules (25 vs. 14.15 on average) and words per skill (383 vs. 236.38) than personalized skills. These two types of skills exhibit similar category distributions, with most rules concerning workflow, follow-up handling, and communication. However, the generic skill contains a larger proportion of commit-related rules (16.0% vs. 7.6%). Personalized skills are not simply specialized versions of the generic skill; their mean TF-IDF similarity to the generic skill is 0.517, while the mean similarity between different developers’ skills is 0.443.
Under our rule-based lexical criterion, 64.7% of personalized rules are unique to a single developer. There is substantial lexical variation in personalized skills across developers. Nevertheless, lexical uniqueness alone does not imply that a rule is broadly applicable or relevant to held-out tasks, nor does it guarantee that the coding agent will follow the rule during execution. These observations suggest that the generic skill benefits from broader coverage of reusable developer practices, whereas many developer-specific rules may have limited opportunities to influence held-out tasks. These observations are consistent with our earlier hypothesis in Section 3.3 that limited per-developer evolution sets may constrain the coverage of personalized skills, whereas pooling interactions across developers enables the generic skill to capture a broader range of reusable guidance.

![Refer to caption](https://arxiv.org/html/2608.10319v3/user_level_forest_plot.svg)

Figure 5: Developer-level differences in task-completion scores across skill conditions (A: no skill; B: personalized skill; C: other-developer skill; D: generic skill). Square markers indicate mean score differences, and horizontal bars show descriptive 95% intervals.

## Appendix E Developer-Level Variation in Skill Effectiveness

We further examine how skill effectiveness varies across developers. As shown in Figure 5, the effect of personalized skills varies substantially. Comparing the personalized-skill and no-skill conditions ($`B-A`$), only 6 of the 13 developers achieve higher task-completion scores under the personalized-skill condition than under the no-skill baseline. Similarly, comparing the target developer’s skill with a skill distilled from another developer ($`B-C`$) reveals no consistent evidence of a personalization benefit. Although the personalized skill achieves higher task-completion scores than the mismatched skill for 8 of the 13 developers, the largest improvements tend to occur for developers with fewer held-out sessions, whose estimates also exhibit substantially wider confidence intervals.
In contrast, the generic skill shows more consistent improvements, outperforming the no-skill baseline for 11 of the 13 developers. This observation suggests that limited developer-agent interaction session trace data make it difficult to reliably identify developer-specific preferences that generalize to held-out tasks.

## Appendix F Prompts used in the personalized skill generation framework

The prompts for evidence-grounded skill refinement, coding-agent execution, task summary, developer simulator and task-completion scoring are shown in Figures 6–10.

![Refer to caption](https://arxiv.org/html/2608.10319v3/02_skill_refinement_prompt.svg)

Figure 6: Prompt for evidence-grounded skill refinement.

![Refer to caption](https://arxiv.org/html/2608.10319v3/05_coding_agent_prompt.svg)

Figure 7: Prompt for coding-agent execution.

![Refer to caption](https://arxiv.org/html/2608.10319v3/01_task_summary_prompt.svg)

Figure 8: Prompt for task summary generation.

![Refer to caption](https://arxiv.org/html/2608.10319v3/07_user_simulator_prompt.svg)

Figure 9: Prompt for developer simulator.

![Refer to caption](https://arxiv.org/html/2608.10319v3/08_session_evaluator_prompt.svg)

Figure 10: Prompt for task-completion scoring.
```
