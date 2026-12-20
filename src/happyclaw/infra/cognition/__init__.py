"""AGI-oriented cognitive layer.

Modules are intentionally independent and testable in isolation:

* :mod:`schema` / :mod:`fusion` — unified multimodal representation.
* :mod:`memory` — long-term episodic memory, schema abstraction and transfer.
* :mod:`knowledge` — unsupervised induction, conflict detection and a versioned ledger.
* :mod:`reasoning` — explainable forward chaining, minimal justification and causal modelling.
* :mod:`planner` / :mod:`plans` — multi-step plans, their durable store and resumption.
* :mod:`registry` — pluggable capability modules with health diagnostics.
* :mod:`evaluation` — reasoning / generalisation / self-improvement benchmarks.
* :mod:`autolearn` — finished turns → episodes + batched knowledge induction.
* :mod:`promotion` — lessons that keep working become knowledge atoms.
* :mod:`questions` — gaps remembered until new knowledge closes them.
* :mod:`rules` — if-then rules induced from statements repeated in documents.
* :mod:`middleware` — recalled lessons/knowledge injected into the first model call.
* :mod:`service` — composition for one agent turn.
"""

from happyclaw.infra.cognition.autolearn import (
    AutoLearner,
    AutoLearnResult,
    TurnDigest,
    autolearn_enabled,
    digest_turn,
)
from happyclaw.infra.cognition.causal_journal import CausalJournal, CausalObservation
from happyclaw.infra.cognition.evaluation import (
    BenchmarkReport,
    BenchmarkSuite,
    DimensionScore,
)
from happyclaw.infra.cognition.feedback import LessonFeedback, LessonStat
from happyclaw.infra.cognition.fusion import MultimodalFuser
from happyclaw.infra.cognition.knowledge import (
    KnowledgeAtom,
    KnowledgeConflict,
    KnowledgeDelta,
    KnowledgeInductor,
    KnowledgeLedger,
    find_conflicts,
)
from happyclaw.infra.cognition.memory import (
    CognitiveMemory,
    ConsolidationResult,
    Episode,
    Schema,
    TransferPlan,
)
from happyclaw.infra.cognition.planner import (
    DecisionPlan,
    DecisionPlanner,
    DecisionStep,
    PlanProgress,
    ReplanResult,
    StepOutcome,
)
from happyclaw.infra.cognition.plans import PlanStore, StoredPlan, continuation
from happyclaw.infra.cognition.promotion import promote_lessons
from happyclaw.infra.cognition.questions import OpenQuestion, QuestionBook
from happyclaw.infra.cognition.reasoning import (
    CausalModel,
    CausalPath,
    Counterfactual,
    Fact,
    Gap,
    Justification,
    ReasoningEngine,
    Rule,
)
from happyclaw.infra.cognition.registry import (
    Capability,
    CapabilityRegistry,
    ModuleHealth,
)
from happyclaw.infra.cognition.rules import LearnedRule, RuleBook, extract_rules
from happyclaw.infra.cognition.schema import Modality, Percept, UnifiedContext
from happyclaw.infra.cognition.service import CognitionResult, CognitionService
from happyclaw.infra.cognition.trust import ModalityTrust

__all__ = [
    "AutoLearnResult",
    "AutoLearner",
    "BenchmarkReport",
    "BenchmarkSuite",
    "Capability",
    "CapabilityRegistry",
    "CausalJournal",
    "CausalModel",
    "CausalObservation",
    "CausalPath",
    "CognitionResult",
    "CognitionService",
    "CognitiveMemory",
    "ConsolidationResult",
    "Counterfactual",
    "DecisionPlan",
    "DecisionPlanner",
    "DecisionStep",
    "DimensionScore",
    "Episode",
    "Fact",
    "Gap",
    "Justification",
    "KnowledgeAtom",
    "KnowledgeConflict",
    "KnowledgeDelta",
    "KnowledgeInductor",
    "KnowledgeLedger",
    "LearnedRule",
    "LessonFeedback",
    "LessonStat",
    "Modality",
    "ModalityTrust",
    "ModuleHealth",
    "MultimodalFuser",
    "OpenQuestion",
    "Percept",
    "PlanProgress",
    "PlanStore",
    "QuestionBook",
    "ReasoningEngine",
    "ReplanResult",
    "Rule",
    "RuleBook",
    "Schema",
    "StepOutcome",
    "StoredPlan",
    "TransferPlan",
    "TurnDigest",
    "UnifiedContext",
    "autolearn_enabled",
    "continuation",
    "digest_turn",
    "extract_rules",
    "find_conflicts",
    "promote_lessons",
]
