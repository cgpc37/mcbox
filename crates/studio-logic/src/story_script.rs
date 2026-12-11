//! NarrativeCraft / Ink-like human- and AI-friendly story script compiler & editor panel.
//!
//! Compiles concise dialogue scripts with knots, speaker bubbles, cinematic directives,
//! variables, jumps, and branching choices into a cleanly laid-out [`NodeGraph`].

use crate::graph::{CompareOp, NodeGraph, NodeId, NodeKind, Value};
use egui::{Color32, RichText, Ui};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const ACCENT_GREEN: Color32 = Color32::from_rgb(91, 194, 54);

/// Built-in NarrativeCraft-inspired showcase story script ("The Whispering Cave").
pub const DEMO_CAVE_STORY: &str = r#"// The Whispering Cave — NarrativeCraft Story Script
#trigger Chloe

=== intro ===
#title The Whispering Cave | Chapter I — The Forest Edge
#fade 0.0 1.5
#fx Moody Horror Cave 0.72
#camera wide_forest
#sound cave_rumble
#objective Follow Chloe to the Whispering Cave
Chloe: "All right, we are not too far from the cave."
#wait 2.5
#camera close_chloe
#give minecraft:filled_map 1
Chloe: "Use the map if you are lost."
* [You don't know what's inside?] -> ask_cave
* [Lead the way, Chloe.] -> enter_cave

=== ask_cave ===
~ cave_trust = "cautious"
#camera close_chloe
#sound dialogue_open
Chloe: "We are going to find out together. Just stay close."
#wait 2.2
Chloe: "Keep your torch ready... just in case."
-> cave_threshold

=== enter_cave ===
~ cave_trust = "bold"
#camera wide_forest
#sound quest_complete
Chloe: "That's the spirit! Right behind me."
-> cave_threshold

=== cave_threshold ===
#camera cave_mouth
#npc_follow Chloe true
#objective Enter the Whispering Cave with Chloe
#sound cave_rumble
Chloe: "Here we are. Listen closely — the stone is humming."
"#;

#[derive(Clone, Debug)]
enum Stmt {
    Node(NodeKind),
    BranchCond {
        var: String,
        op: CompareOp,
        value: Value,
        true_knot: String,
        false_knot: Option<String>,
        line: usize,
    },
    Choices {
        options: Vec<(String, String, usize)>, // (label, target_knot, line)
    },
    Jump {
        target_knot: String,
        line: usize,
    },
}

#[derive(Clone, Debug)]
struct ParsedKnot {
    name: String,
    stmts: Vec<Stmt>,
}

struct ParsedStory {
    trigger_hint: Option<String>,
    knots: Vec<ParsedKnot>,
}

/// Compiles a NarrativeCraft / Ink-like story script into a validated, cleanly laid-out [`NodeGraph`].
///
/// - If `trigger_npc` is non-empty (and not `"on_start"` / `"start"`), the entry node is
///   `NodeKind::OnNpcInteract { npc: trigger_npc }`.
/// - Otherwise if the script contains `#trigger <name>`, that NPC triggers the story.
/// - Otherwise the entry node is `NodeKind::OnStart`.
pub fn compile_story_to_graph(source: &str, trigger_npc: &str) -> Result<NodeGraph, String> {
    let parsed = parse_story(source)?;
    if parsed.knots.is_empty() {
        return Err("Story script is empty — add at least one dialogue line or knot.".to_string());
    }

    let mut knot_index: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, k) in parsed.knots.iter().enumerate() {
        if knot_index.insert(k.name.clone(), idx).is_some() {
            return Err(format!("Duplicate knot '=== {} ==='", k.name));
        }
    }

    // Validate all jump / choice / condition targets before constructing nodes.
    for knot in &parsed.knots {
        for stmt in &knot.stmts {
            match stmt {
                Stmt::Choices { options } => {
                    for (_, target, line) in options {
                        if !target.eq_ignore_ascii_case("END") && !knot_index.contains_key(target) {
                            return Err(format!(
                                "Line {line}: choice targets undefined knot '{target}'"
                            ));
                        }
                    }
                }
                Stmt::Jump { target_knot, line } => {
                    if !target_knot.eq_ignore_ascii_case("END")
                        && !knot_index.contains_key(target_knot)
                    {
                        return Err(format!(
                            "Line {line}: jump '-> {target_knot}' targets undefined knot '{target_knot}'"
                        ));
                    }
                }
                Stmt::BranchCond {
                    true_knot,
                    false_knot,
                    line,
                    ..
                } => {
                    if !true_knot.eq_ignore_ascii_case("END") && !knot_index.contains_key(true_knot)
                    {
                        return Err(format!(
                            "Line {line}: condition targets undefined knot '{true_knot}'"
                        ));
                    }
                    if let Some(fk) = false_knot
                        && !fk.eq_ignore_ascii_case("END")
                        && !knot_index.contains_key(fk)
                    {
                        return Err(format!(
                            "Line {line}: else branch targets undefined knot '{fk}'"
                        ));
                    }
                }
                Stmt::Node(_) => {}
            }
        }
    }

    // Compute BFS traversal order & horizontal depth per knot for clean non-overlapping layout.
    let mut depth_map: BTreeMap<usize, usize> = BTreeMap::new();
    let mut layout_order: Vec<usize> = Vec::with_capacity(parsed.knots.len());
    let mut visited: BTreeSet<usize> = BTreeSet::new();
    let mut queue: VecDeque<(usize, usize)> = VecDeque::new();
    queue.push_back((0, 0));
    visited.insert(0);

    while let Some((k_idx, depth)) = queue.pop_front() {
        depth_map.insert(k_idx, depth);
        layout_order.push(k_idx);
        for stmt in &parsed.knots[k_idx].stmts {
            let targets: Vec<&str> = match stmt {
                Stmt::Choices { options } => options.iter().map(|(_, t, _)| t.as_str()).collect(),
                Stmt::Jump { target_knot, .. } => vec![target_knot.as_str()],
                Stmt::BranchCond {
                    true_knot,
                    false_knot,
                    ..
                } => {
                    let mut v = vec![true_knot.as_str()];
                    if let Some(f) = false_knot {
                        v.push(f.as_str());
                    }
                    v
                }
                Stmt::Node(_) => Vec::new(),
            };
            for t in targets {
                if let Some(&next_idx) = knot_index.get(t)
                    && visited.insert(next_idx)
                {
                    queue.push_back((next_idx, depth + 1));
                }
            }
        }
    }
    for k_idx in 0..parsed.knots.len() {
        if visited.insert(k_idx) {
            depth_map.insert(k_idx, 0);
            layout_order.push(k_idx);
        }
    }

    let mut graph = NodeGraph::new();

    // Create entry event node on the far left of row 0.
    let effective_trigger = {
        let trimmed = trigger_npc.trim();
        if !trimmed.is_empty() {
            Some(trimmed.to_string())
        } else {
            parsed.trigger_hint.clone()
        }
    };
    let entry_kind = match effective_trigger {
        Some(npc)
            if !npc.is_empty()
                && !npc.eq_ignore_ascii_case("on_start")
                && !npc.eq_ignore_ascii_case("start") =>
        {
            NodeKind::OnNpcInteract { npc }
        }
        _ => NodeKind::OnStart,
    };
    let entry_node = graph.add_node_with_comment([40.0, 50.0], entry_kind, "Story entry trigger");

    // Pass 1: materialize all nodes per knot on dedicated non-overlapping horizontal bands.
    let col_step = 300.0_f32;
    let mut knot_entry_nodes: BTreeMap<usize, NodeId> = BTreeMap::new();
    let mut pending_jumps: Vec<(NodeId, usize, String)> = Vec::new();
    let mut cursor_y = 50.0_f32;

    for &k_idx in &layout_order {
        let knot = &parsed.knots[k_idx];
        let depth = depth_map.get(&k_idx).copied().unwrap_or(0);
        let start_x = 340.0 + (depth.min(3) as f32) * 140.0;
        let mut x = start_x;
        let row_y = cursor_y;
        let mut max_row_h = 190.0_f32;

        let mut first_in_knot: Option<NodeId> = None;
        let mut prev_exec: Option<(NodeId, usize)> = None;
        let mut last_speaker_prompt: Option<String> = None;

        for stmt in &knot.stmts {
            match stmt {
                Stmt::Node(kind) => {
                    if let NodeKind::WorldSpeechBubble { speaker, text, .. }
                    | NodeKind::Dialogue { speaker, text, .. } = kind
                    {
                        last_speaker_prompt = Some(if speaker.is_empty() {
                            text.clone()
                        } else {
                            format!("{speaker}: {text}")
                        });
                    }
                    if let NodeKind::SetVar { name, value } = kind {
                        graph
                            .variables
                            .entry(name.clone())
                            .or_insert_with(|| value.clone());
                    }
                    let comment = if first_in_knot.is_none() {
                        format!("=== {} ===", knot.name)
                    } else {
                        String::new()
                    };
                    let nid = graph.add_node_with_comment([x, row_y], kind.clone(), comment);
                    max_row_h = max_row_h.max(estimated_story_node_height(kind));
                    if first_in_knot.is_none() {
                        first_in_knot = Some(nid);
                    }
                    if let Some((prev_id, prev_port)) = prev_exec {
                        graph.connect_exec_fan_in((prev_id, prev_port), (nid, 0))?;
                    }
                    prev_exec = Some((nid, 0));
                    x += col_step;
                }
                Stmt::BranchCond {
                    var,
                    op,
                    value,
                    true_knot,
                    false_knot,
                    ..
                } => {
                    graph
                        .variables
                        .entry(var.clone())
                        .or_insert_with(|| Value::default_for(value.port_kind()));
                    let cmp_kind = NodeKind::CompareVar {
                        name: var.clone(),
                        op: *op,
                        value: value.clone(),
                    };
                    let cmp_id = graph.add_node([x, row_y + 150.0], cmp_kind);
                    let comment = if first_in_knot.is_none() {
                        format!("=== {} ===", knot.name)
                    } else {
                        String::new()
                    };
                    let branch_id = graph.add_node_with_comment([x, row_y], NodeKind::Branch, comment);
                    max_row_h = max_row_h.max(310.0);
                    graph.connect((cmp_id, 0), (branch_id, 1))?;

                    if first_in_knot.is_none() {
                        first_in_knot = Some(branch_id);
                    }
                    if let Some((prev_id, prev_port)) = prev_exec {
                        graph.connect_exec_fan_in((prev_id, prev_port), (branch_id, 0))?;
                    }
                    if !true_knot.eq_ignore_ascii_case("END") {
                        pending_jumps.push((branch_id, 0, true_knot.clone()));
                    }
                    if let Some(fk) = false_knot {
                        if !fk.eq_ignore_ascii_case("END") {
                            pending_jumps.push((branch_id, 1, fk.clone()));
                        }
                        prev_exec = None;
                    } else {
                        // False branch continues inline with remaining statements in this knot.
                        prev_exec = Some((branch_id, 1));
                    }
                    x += col_step;
                }
                Stmt::Choices { options } => {
                    let labels: Vec<String> = options.iter().map(|(lbl, _, _)| lbl.clone()).collect();
                    let prompt = last_speaker_prompt
                        .take()
                        .unwrap_or_else(|| "Choose a response".to_string());
                    let choice_kind = NodeKind::Choice {
                        prompt,
                        options: labels,
                    };
                    max_row_h = max_row_h.max(estimated_story_node_height(&choice_kind));
                    let comment = if first_in_knot.is_none() {
                        format!("=== {} ===", knot.name)
                    } else {
                        String::new()
                    };
                    let choice_id =
                        graph.add_node_with_comment([x, row_y], choice_kind, comment);
                    if first_in_knot.is_none() {
                        first_in_knot = Some(choice_id);
                    }
                    if let Some((prev_id, prev_port)) = prev_exec {
                        graph.connect_exec_fan_in((prev_id, prev_port), (choice_id, 0))?;
                    }
                    for (opt_idx, (_, target, _)) in options.iter().enumerate() {
                        if !target.eq_ignore_ascii_case("END") {
                            pending_jumps.push((choice_id, opt_idx, target.clone()));
                        }
                    }
                    prev_exec = None;
                    x += col_step;
                }
                Stmt::Jump { target_knot, .. } => {
                    if let Some((prev_id, prev_port)) = prev_exec.take() {
                        if !target_knot.eq_ignore_ascii_case("END") {
                            pending_jumps.push((prev_id, prev_port, target_knot.clone()));
                        }
                    } else if first_in_knot.is_none() {
                        // A knot containing only a jump gets a zero-second pass-through anchor.
                        let anchor = graph.add_node_with_comment(
                            [x, row_y],
                            NodeKind::Wait { seconds: 0.0 },
                            format!("=== {} ===", knot.name),
                        );
                        first_in_knot = Some(anchor);
                        if !target_knot.eq_ignore_ascii_case("END") {
                            pending_jumps.push((anchor, 0, target_knot.clone()));
                        }
                        x += col_step;
                    }
                }
            }
        }

        // Empty knot fallback anchor so jumps targeting it stay valid.
        let entry = match first_in_knot {
            Some(id) => id,
            None => graph.add_node_with_comment(
                [x, row_y],
                NodeKind::Wait { seconds: 0.0 },
                format!("=== {} ===", knot.name),
            ),
        };
        knot_entry_nodes.insert(k_idx, entry);
        cursor_y += max_row_h + 60.0;
    }

    // Wire entry trigger -> knot 0 entry node.
    if let Some(&first_knot_entry) = knot_entry_nodes.get(&0) {
        graph.connect_exec_fan_in((entry_node, 0), (first_knot_entry, 0))?;
    }

    // Pass 2: wire all choice outputs, branches, and jumps to their target knot's first node.
    for (from_node, from_port, target_name) in pending_jumps {
        if let Some(&target_k_idx) = knot_index.get(&target_name)
            && let Some(&target_node) = knot_entry_nodes.get(&target_k_idx)
        {
            graph.connect_exec_fan_in((from_node, from_port), (target_node, 0))?;
        }
    }

    Ok(graph)
}

/// Sleek monospace Ink / NarrativeCraft story script editor with `Compile to Node Graph` button
/// and collapsible syntax cheat sheet.
///
/// Returns `Some(NodeGraph)` on the frame the user compiles a valid script.
pub fn story_script_panel(
    ui: &mut Ui,
    source: &mut String,
    last_status: &mut String,
) -> Option<NodeGraph> {
    let mut compiled_graph = None;

    ui.horizontal_wrapped(|ui| {
        if ui
            .button(
                RichText::new("▶ Compile to Node Graph")
                    .strong()
                    .color(ACCENT_GREEN),
            )
            .on_hover_text("Compile this Ink-style story script into a visual NodeGraph")
            .clicked()
        {
            let trigger = infer_trigger_from_source(source);
            match compile_story_to_graph(source, &trigger) {
                Ok(graph) => {
                    *last_status = format!(
                        "Compiled OK: {} nodes, {} links (trigger: {})",
                        graph.nodes.len(),
                        graph.links.len(),
                        if trigger.is_empty() {
                            "OnStart"
                        } else {
                            trigger.as_str()
                        }
                    );
                    compiled_graph = Some(graph);
                }
                Err(err) => {
                    *last_status = format!("Error: {err}");
                }
            }
        }

        if ui
            .small_button("Load Cave Demo")
            .on_hover_text("Load the built-in Whispering Cave NarrativeCraft story")
            .clicked()
        {
            *source = DEMO_CAVE_STORY.to_string();
            *last_status = "Loaded DEMO_CAVE_STORY — click Compile to Node Graph.".to_string();
        }
    });

    if !last_status.is_empty() {
        let is_err = last_status.starts_with("Error:");
        let col = if is_err {
            Color32::from_rgb(245, 96, 96)
        } else {
            ACCENT_GREEN
        };
        ui.label(RichText::new(last_status.as_str()).small().color(col));
    }

    ui.separator();

    egui::CollapsingHeader::new(RichText::new("Syntax Cheat Sheet").small().strong())
        .default_open(false)
        .show(ui, |ui| {
            let cheat = [
                ("=== knot_name ===", "Start a named story knot"),
                ("Chloe: \"Hello!\"", "World speech bubble above speaker"),
                ("* [Choice text] -> knot", "Branching choice wired to knot"),
                ("-> knot_name", "Jump directly to another knot"),
                ("~ var = value", "Set graph variable (bool / num / text)"),
                ("#camera <name>", "Switch active camera"),
                ("#fade <0..1> <secs>", "Fade screen to/from black"),
                ("#title <Title> | <Sub>", "Display cinematic title card"),
                ("#objective <text>", "Update HUD objective tracker"),
                ("#npc_follow <npc> <bool>", "Toggle NPC follow behavior"),
                ("#fx <preset> <0..1>", "Apply Post-FX preset"),
                ("#sound <name> [vol]", "Play SFX or procedural cue"),
                ("#cutscene <name>", "Play named timeline cutscene"),
                ("#give <item> <count>", "Grant item to player inventory"),
                ("#wait <secs>", "Pause beat before next line"),
            ];
            egui::Grid::new("story_script_cheat_sheet")
                .num_columns(2)
                .spacing([10.0, 2.0])
                .striped(true)
                .show(ui, |ui| {
                    for (syntax, desc) in cheat {
                        ui.label(
                            RichText::new(syntax)
                                .monospace()
                                .small()
                                .color(Color32::from_rgb(138, 206, 250)),
                        );
                        ui.label(RichText::new(desc).small().weak());
                        ui.end_row();
                    }
                });
        });

    ui.add_space(4.0);

    egui::ScrollArea::vertical()
        .id_salt("studio_logic_story_script_editor")
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(source)
                    .code_editor()
                    .desired_rows(22)
                    .desired_width(f32::INFINITY)
                    .hint_text("=== intro ===\nChloe: \"All right, we are not too far from the cave.\""),
            );
        });

    compiled_graph
}

fn infer_trigger_from_source(source: &str) -> String {
    for raw in source.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("#trigger ") {
            return rest.trim().trim_matches('"').to_string();
        }
    }
    for raw in source.lines() {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with("//")
            || line.starts_with('#')
            || line.starts_with("===")
            || line.starts_with('*')
            || line.starts_with("->")
            || line.starts_with('~')
        {
            continue;
        }
        if let Some((speaker, _)) = parse_speaker_line(line) {
            return speaker;
        }
    }
    String::new()
}

fn parse_story(source: &str) -> Result<ParsedStory, String> {
    let mut knots: Vec<ParsedKnot> = Vec::new();
    let mut trigger_hint: Option<String> = None;

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_inline_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }

        // Top-level or inline trigger hint `#trigger <npc>`
        if let Some(rest) = line.strip_prefix("#trigger")
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            let name = rest.trim().trim_matches('"').to_string();
            if !name.is_empty() {
                trigger_hint = Some(name);
            }
            continue;
        }

        // Knot header: `=== knot_name ===` (or `== knot_name ==`)
        if line.starts_with("==") {
            let name = line.trim_matches('=').trim().to_string();
            if name.is_empty() {
                return Err(format!("Line {line_no}: empty knot name"));
            }
            knots.push(ParsedKnot {
                name,
                stmts: Vec::new(),
            });
            continue;
        }

        // Ensure an implicit starting knot exists if author wrote lines before any `=== ... ===`.
        if knots.is_empty() {
            knots.push(ParsedKnot {
                name: "start".to_string(),
                stmts: Vec::new(),
            });
        }
        let current = knots.last_mut().expect("knot exists");

        // Branching choice: `* [Choice text] -> target_knot` (or `+ [Choice text] -> target_knot`)
        if line.starts_with('*') || line.starts_with('+') {
            let (label, target) = parse_choice_line(line, line_no)?;
            if let Some(Stmt::Choices { options }) = current.stmts.last_mut() {
                options.push((label, target, line_no));
            } else {
                current.stmts.push(Stmt::Choices {
                    options: vec![(label, target, line_no)],
                });
            }
            continue;
        }

        // Jump: `-> target_knot`
        if let Some(rest) = line.strip_prefix("->") {
            let target = rest.trim().to_string();
            if target.is_empty() {
                return Err(format!("Line {line_no}: missing jump target after '->'"));
            }
            current.stmts.push(Stmt::Jump {
                target_knot: target,
                line: line_no,
            });
            continue;
        }

        // Variable assignment: `~ var = value`
        if let Some(rest) = line.strip_prefix('~') {
            let (name, value) = parse_set_var(rest, line_no)?;
            current
                .stmts
                .push(Stmt::Node(NodeKind::SetVar { name, value }));
            continue;
        }

        // Conditional branch: `{ var == "active" } -> target_knot` (optional `| else_knot`)
        if line.starts_with('{') {
            let stmt = parse_condition_line(line, line_no)?;
            current.stmts.push(stmt);
            continue;
        }

        // Directive tag: `#directive ...`
        if let Some(rest) = line.strip_prefix('#') {
            let node = parse_directive(rest, line_no)?;
            current.stmts.push(Stmt::Node(node));
            continue;
        }

        // Dialogue line: `Speaker: "Text..."`
        if let Some((speaker, text)) = parse_speaker_line(line) {
            let secs = auto_speech_duration(&text);
            current.stmts.push(Stmt::Node(NodeKind::WorldSpeechBubble {
                speaker,
                text,
                seconds: secs,
            }));
            continue;
        }

        // Bare narration line falls back to a narrator speech bubble.
        let text = unquote(line);
        let secs = auto_speech_duration(&text);
        current.stmts.push(Stmt::Node(NodeKind::WorldSpeechBubble {
            speaker: "Narrator".to_string(),
            text,
            seconds: secs,
        }));
    }

    Ok(ParsedStory {
        trigger_hint,
        knots,
    })
}

fn strip_inline_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => in_quotes = !in_quotes,
            b'/' if !in_quotes && i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                return &line[..i];
            }
            _ => {}
        }
        i += 1;
    }
    line
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t[1..t.len() - 1].replace("\\\"", "\"")
    } else {
        t.to_string()
    }
}

fn auto_speech_duration(text: &str) -> f32 {
    (1.8 + text.chars().count() as f32 * 0.045).clamp(2.5, 6.5)
}

fn parse_speaker_line(line: &str) -> Option<(String, String)> {
    let colon = line.find(':')?;
    let speaker = line[..colon].trim();
    if speaker.is_empty() || speaker.len() > 48 {
        return None;
    }
    let text = unquote(&line[colon + 1..]);
    Some((speaker.to_string(), text))
}

fn parse_choice_line(line: &str, line_no: usize) -> Result<(String, String), String> {
    let body = line.trim_start_matches(['*', '+']).trim();
    let (choice_part, target_part) = body
        .split_once("->")
        .ok_or_else(|| format!("Line {line_no}: choice must end with '-> target_knot'"))?;
    let choice_trimmed = choice_part.trim();
    let label = if choice_trimmed.starts_with('[') && choice_trimmed.ends_with(']') {
        choice_trimmed[1..choice_trimmed.len() - 1].trim().to_string()
    } else {
        unquote(choice_trimmed)
    };
    let target = target_part.trim().to_string();
    if label.is_empty() {
        return Err(format!("Line {line_no}: empty choice label"));
    }
    if target.is_empty() {
        return Err(format!("Line {line_no}: missing target knot after '->'"));
    }
    Ok((label, target))
}

fn parse_set_var(rest: &str, line_no: usize) -> Result<(String, Value), String> {
    let (lhs, rhs) = rest
        .split_once('=')
        .ok_or_else(|| format!("Line {line_no}: variable assignment must use '~ name = value'"))?;
    let name = lhs.trim().to_string();
    if name.is_empty() {
        return Err(format!("Line {line_no}: missing variable name after '~'"));
    }
    Ok((name, parse_literal_value(rhs.trim())))
}

fn parse_literal_value(raw: &str) -> Value {
    let t = raw.trim();
    if t.eq_ignore_ascii_case("true") {
        return Value::Bool(true);
    }
    if t.eq_ignore_ascii_case("false") {
        return Value::Bool(false);
    }
    if !(t.starts_with('"') && t.ends_with('"'))
        && let Ok(num) = t.parse::<f64>()
    {
        return Value::Number(num);
    }
    Value::Text(unquote(t))
}

fn parse_condition_line(line: &str, line_no: usize) -> Result<Stmt, String> {
    let close = line
        .find('}')
        .ok_or_else(|| format!("Line {line_no}: unclosed '{{' in condition"))?;
    let expr = line[1..close].trim();
    let after = line[close + 1..].trim();

    let (op, sym) = [
        (CompareOp::Eq, "=="),
        (CompareOp::Ne, "!="),
        (CompareOp::Le, "<="),
        (CompareOp::Ge, ">="),
        (CompareOp::Lt, "<"),
        (CompareOp::Gt, ">"),
    ]
    .into_iter()
    .find(|(_, s)| expr.contains(s))
    .ok_or_else(|| format!("Line {line_no}: condition '{expr}' missing comparison operator"))?;

    let (var_part, val_part) = expr.split_once(sym).expect("operator found");
    let var = var_part.trim().to_string();
    let value = parse_literal_value(val_part.trim());

    let after_arrow = after
        .strip_prefix("->")
        .ok_or_else(|| format!("Line {line_no}: condition must be followed by '-> target_knot'"))?
        .trim();
    let (true_knot, false_knot) = if let Some((t, f)) = after_arrow.split_once('|') {
        (t.trim().to_string(), Some(f.trim().to_string()))
    } else {
        (after_arrow.to_string(), None)
    };
    if true_knot.is_empty() {
        return Err(format!("Line {line_no}: missing target knot after '->'"));
    }

    Ok(Stmt::BranchCond {
        var,
        op,
        value,
        true_knot,
        false_knot,
        line: line_no,
    })
}

fn parse_directive(rest: &str, line_no: usize) -> Result<NodeKind, String> {
    let rest = rest.trim();
    let (cmd, args) = match rest.find(char::is_whitespace) {
        Some(pos) => (&rest[..pos], rest[pos..].trim()),
        None => (rest, ""),
    };

    match cmd.to_ascii_lowercase().as_str() {
        "camera" => {
            if args.is_empty() {
                return Err(format!("Line {line_no}: #camera requires a camera name"));
            }
            Ok(NodeKind::SwitchCamera {
                camera: unquote(args),
            })
        }
        "fade" => {
            let parts: Vec<&str> = args.split_whitespace().collect();
            let to_black = parts
                .first()
                .ok_or_else(|| format!("Line {line_no}: #fade requires <0..1> [seconds]"))?
                .parse::<f32>()
                .map_err(|_| format!("Line {line_no}: invalid fade target '{}'", parts[0]))?;
            let seconds = match parts.get(1) {
                Some(s) => s
                    .parse::<f32>()
                    .map_err(|_| format!("Line {line_no}: invalid fade seconds '{s}'"))?,
                None => 1.0,
            };
            Ok(NodeKind::FadeScreen {
                to_black: to_black.clamp(0.0, 1.0),
                seconds: seconds.max(0.0),
            })
        }
        "title" => {
            let segments: Vec<&str> = args.split('|').map(str::trim).collect();
            let title = unquote(segments.first().copied().unwrap_or(""));
            if title.is_empty() {
                return Err(format!(
                    "Line {line_no}: #title requires '<title> | <subtitle>'"
                ));
            }
            let subtitle = segments.get(1).map(|s| unquote(s)).unwrap_or_default();
            let seconds = match segments.get(2) {
                Some(s) => s
                    .parse::<f32>()
                    .map_err(|_| format!("Line {line_no}: invalid title duration '{s}'"))?,
                None => 4.0,
            };
            Ok(NodeKind::ShowTitleCard {
                title,
                subtitle,
                seconds: seconds.max(0.1),
            })
        }
        "objective" => {
            let text = unquote(args);
            if text.is_empty() {
                return Err(format!("Line {line_no}: #objective requires text"));
            }
            Ok(NodeKind::SetObjective { text })
        }
        "npc_follow" => {
            let parts: Vec<&str> = args.split_whitespace().collect();
            let npc = parts
                .first()
                .ok_or_else(|| format!("Line {line_no}: #npc_follow requires <name> <true|false>"))?
                .trim_matches('"')
                .to_string();
            let follow_player = match parts.get(1) {
                Some(b) => b.parse::<bool>().map_err(|_| {
                    format!("Line {line_no}: #npc_follow expects true or false, got '{b}'")
                })?,
                None => true,
            };
            Ok(NodeKind::NpcFollow { npc, follow_player })
        }
        "fx" => {
            if args.is_empty() {
                return Err(format!(
                    "Line {line_no}: #fx requires <preset> [intensity]"
                ));
            }
            let tokens: Vec<&str> = args.split_whitespace().collect();
            let (preset, intensity) = if tokens.len() >= 2
                && let Ok(val) = tokens[tokens.len() - 1].parse::<f32>()
            {
                (
                    unquote(&tokens[..tokens.len() - 1].join(" ")),
                    val.clamp(0.0, 1.0),
                )
            } else {
                (unquote(args), 0.8)
            };
            Ok(NodeKind::SetPostFx { preset, intensity })
        }
        "sound" => {
            let parts: Vec<&str> = args.split_whitespace().collect();
            let sound = parts
                .first()
                .ok_or_else(|| format!("Line {line_no}: #sound requires a sound name"))?
                .trim_matches('"')
                .to_string();
            let volume = match parts.get(1) {
                Some(v) => v
                    .parse::<f32>()
                    .map_err(|_| format!("Line {line_no}: invalid sound volume '{v}'"))?,
                None => 1.0,
            };
            let pitch = match parts.get(2) {
                Some(p) => p
                    .parse::<f32>()
                    .map_err(|_| format!("Line {line_no}: invalid sound pitch '{p}'"))?,
                None => 1.0,
            };
            Ok(NodeKind::PlaySound {
                sound,
                volume: volume.clamp(0.0, 2.0),
                pitch: pitch.clamp(0.25, 2.5),
            })
        }
        "cutscene" => {
            if args.is_empty() {
                return Err(format!("Line {line_no}: #cutscene requires a sequence name"));
            }
            Ok(NodeKind::PlayCutscene {
                sequence: unquote(args),
            })
        }
        "give" => {
            let parts: Vec<&str> = args.split_whitespace().collect();
            let item = parts
                .first()
                .ok_or_else(|| format!("Line {line_no}: #give requires <item> [count]"))?
                .trim_matches('"')
                .to_string();
            let count = match parts.get(1) {
                Some(c) => c
                    .parse::<u32>()
                    .map_err(|_| format!("Line {line_no}: invalid item count '{c}'"))?,
                None => 1,
            };
            Ok(NodeKind::GiveItem {
                item,
                count: count.max(1),
            })
        }
        "wait" => {
            let seconds = args
                .parse::<f32>()
                .map_err(|_| format!("Line {line_no}: #wait requires seconds, got '{args}'"))?;
            Ok(NodeKind::Wait {
                seconds: seconds.max(0.0),
            })
        }
        "mode" | "player_mode" => {
            if args.is_empty() {
                return Err(format!("Line {line_no}: #mode requires a player mode name"));
            }
            Ok(NodeKind::SetPlayerMode {
                mode: unquote(args),
            })
        }
        "time" => {
            let time = args
                .parse::<f32>()
                .map_err(|_| format!("Line {line_no}: #time requires 0..1 float, got '{args}'"))?;
            Ok(NodeKind::SetTimeOfDay {
                time: time.clamp(0.0, 1.0),
            })
        }
        "subtitle" => {
            let text = unquote(args);
            Ok(NodeKind::ShowSubtitle {
                seconds: auto_speech_duration(&text),
                text,
            })
        }
        "dialogue" => {
            let (speaker, text) = parse_speaker_line(args).ok_or_else(|| {
                format!("Line {line_no}: #dialogue expects 'Speaker: \"text\"'")
            })?;
            Ok(NodeKind::Dialogue {
                portrait_skin: speaker.to_lowercase(),
                speaker,
                text,
            })
        }
        other => Err(format!("Line {line_no}: unknown story directive '#{other}'")),
    }
}

fn estimated_story_node_height(kind: &NodeKind) -> f32 {
    match kind {
        NodeKind::Choice { options, .. } => 120.0 + options.len() as f32 * 46.0,
        NodeKind::Dialogue { .. } | NodeKind::WorldSpeechBubble { .. } => 170.0,
        NodeKind::ShowTitleCard { .. } => 150.0,
        _ => 130.0,
    }
}
