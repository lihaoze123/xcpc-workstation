//! Compile-time embedded official XCPC skills and reference documents.

/// A reference document embedded alongside a built-in skill.
#[derive(Debug, Clone, Copy)]
pub struct BuiltinReference {
    /// Relative path inside the skill directory (e.g. `"mistake-taxonomy.md"`).
    pub path: &'static str,
    /// Raw UTF-8 markdown content.
    pub content: &'static str,
}

/// A compile-time embedded official skill.
#[derive(Debug, Clone, Copy)]
pub struct BuiltinSkill {
    /// Canonical skill name (matches YAML frontmatter `name`).
    pub name: &'static str,
    /// Raw `SKILL.md` content (including YAML frontmatter).
    pub skill_md: &'static str,
    /// Embedded sibling / child reference documents accessible via `load_skill(name, reference)`.
    pub references: &'static [BuiltinReference],
}

const PROBLEM_CREATOR_SKILL: &str =
    include_str!("../../../../skills/xcpc-problem-creator/SKILL.md");
const PROBLEM_CREATOR_MISTAKE_TAXONOMY: &str =
    include_str!("../../../../skills/xcpc-problem-creator/mistake-taxonomy.md");
const JUDGE_VALIDATOR_SKILL: &str =
    include_str!("../../../../skills/xcpc-problem-creator/judge-validator/SKILL.md");
const SOLUTIONS_TUTORIAL_SKILL: &str =
    include_str!("../../../../skills/xcpc-problem-creator/solutions-tutorial/SKILL.md");
const WRONG_GEN_SKILL: &str =
    include_str!("../../../../skills/xcpc-problem-creator/wrong-gen/SKILL.md");
const TRAINING_REVIEW_SKILL: &str =
    include_str!("../../../../skills/xcpc-training-review/SKILL.md");
const TRD_CURATOR_SKILL: &str = include_str!("../../../../skills/xcpc-trd-curator/SKILL.md");
const PLUGIN_CREATOR_SKILL: &str = include_str!("../../../../skills/xcpc-plugin-creator/SKILL.md");

const PROBLEM_CREATOR_REFS: &[BuiltinReference] = &[
    BuiltinReference {
        path: "mistake-taxonomy.md",
        content: PROBLEM_CREATOR_MISTAKE_TAXONOMY,
    },
    BuiltinReference {
        path: "judge-validator/SKILL.md",
        content: JUDGE_VALIDATOR_SKILL,
    },
    BuiltinReference {
        path: "solutions-tutorial/SKILL.md",
        content: SOLUTIONS_TUTORIAL_SKILL,
    },
    BuiltinReference {
        path: "wrong-gen/SKILL.md",
        content: WRONG_GEN_SKILL,
    },
];

const WRONG_GEN_REFS: &[BuiltinReference] = &[BuiltinReference {
    path: "mistake-taxonomy.md",
    content: PROBLEM_CREATOR_MISTAKE_TAXONOMY,
}];

/// All official skills embedded into the binary at compile time.
pub const BUILTIN_SKILLS: &[BuiltinSkill] = &[
    BuiltinSkill {
        name: "xcpc-problem-creator",
        skill_md: PROBLEM_CREATOR_SKILL,
        references: PROBLEM_CREATOR_REFS,
    },
    BuiltinSkill {
        name: "xcpc-judge-validator",
        skill_md: JUDGE_VALIDATOR_SKILL,
        references: &[],
    },
    BuiltinSkill {
        name: "xcpc-solutions-tutorial",
        skill_md: SOLUTIONS_TUTORIAL_SKILL,
        references: &[],
    },
    BuiltinSkill {
        name: "xcpc-wrong-gen",
        skill_md: WRONG_GEN_SKILL,
        references: WRONG_GEN_REFS,
    },
    BuiltinSkill {
        name: "xcpc-training-review",
        skill_md: TRAINING_REVIEW_SKILL,
        references: &[],
    },
    BuiltinSkill {
        name: "xcpc-trd-curator",
        skill_md: TRD_CURATOR_SKILL,
        references: &[],
    },
    BuiltinSkill {
        name: "xcpc-plugin-creator",
        skill_md: PLUGIN_CREATOR_SKILL,
        references: &[],
    },
];
