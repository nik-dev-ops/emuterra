//! The design's agent forwarding, as the **window** asks it: the table of the
//! rule, and the two panels.
//!
//! ## The table
//!
//! `host × setting × person` — 3 × 3 × 2. The **host's** `ForwardAgent` and
//! the program's `ssh.forward_agent` are two independent decisions, and the
//! forwarding happens only where they **agree**. The person's answer is the
//! third column, and it is only asked in the cells where the rule says *ask*.
//!
//! | the host says | the setting says | the person says | forwarded? |
//! |---|---|---|---|
//! | `no` | `no` | either | **no** — the config is a refusal |
//! | `no` | `ask` | either | **no** |
//! | `no` | `yes` | either | **no** |
//! | `ask` | `no` | either | **no** |
//! | `ask` | `ask` | yes | **yes** (after the question) |
//! | `ask` | `ask` | no | **no** |
//! | `ask` | `yes` | either | **ask** |
//! | `yes` | `no` | either | **no** |
//! | `yes` | `ask` | yes | **yes** (after the question) |
//! | `yes` | `ask` | no | **no** |
//! | `yes` | `yes` | either | **yes** — the person is not asked |
//!
//! The last row is the one a reader argues with: the person is **not** asked
//! when both say yes, because there is nothing left to decide. The rows
//! where one of them says `ask` are the ones where the person is asked, and
//! their answer decides.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use emuterra_sshconf::ForwardPolicy;
use emuterra_sshcore::AgentForwardDecider;
use emuterra_ui::connect::BridgeAgentForward;
use emuterra_ui::prompt::{prompt_channel, PromptReply, PromptRequest, FORWARD_AGENT};

/// The three words, in the order the table uses them.
const POLICIES: [ForwardPolicy; 3] = [ForwardPolicy::No, ForwardPolicy::Ask, ForwardPolicy::Yes];

/// The two answers a person can give.
const ANSWERS: [bool; 2] = [true, false];

/// The number of questions the bridge was asked.
fn questions(count: &Arc<AtomicUsize>) -> usize {
    count.load(Ordering::SeqCst)
}

#[test]
fn agent_forwarding_is_refused_unless_both_say_yes() {
    for host in POLICIES {
        for setting in POLICIES {
            for person in ANSWERS {
                let (bridge, mut inbox) = prompt_channel();
                let count = Arc::new(AtomicUsize::new(0));
                let counter = Arc::clone(&count);

                // The **person**: a thread that answers the question the
                // window would have drawn, and counts that it was asked.
                let answerer = std::thread::spawn(move || {
                    // The question is asked **only** in the cells where the
                    // rule says *ask*; the loop waits for one, with a bound.
                    for _ in 0..60 {
                        if let Some((id, request)) = inbox.poll() {
                            assert!(
                                matches!(request, PromptRequest::AgentForward { .. }),
                                "an unexpected question: {request:?}"
                            );
                            counter.fetch_add(1, Ordering::SeqCst);
                            let reply = if person {
                                PromptReply::AgentForward { allow: true }
                            } else {
                                PromptReply::AgentForward { allow: false }
                            };
                            inbox.answer(id, reply);
                            return;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    }
                });

                let decider = BridgeAgentForward::new(bridge, host, setting);
                let forwarded = decider.allow("web-1");
                answerer.join().expect("the answerer thread");

                // What the rule says for this cell — **written out**, and not
                // computed with the function under test: a test that asks the
                // code what it should answer proves nothing, and the
                // mutation (`decide` answering `Yes` for `Ask`) would follow
                // the mutation and stay green.
                let expected = match (host, setting) {
                    // The host's config is a refusal, and the program's own
                    // switch is a refusal: neither is overridden.
                    (ForwardPolicy::No, _) | (_, ForwardPolicy::No) => false,
                    // Both say yes: the person is not asked.
                    (ForwardPolicy::Yes, ForwardPolicy::Yes) => true,
                    // Everything else asks.
                    _ => person,
                };
                assert_eq!(
                    forwarded, expected,
                    "host={host:?} setting={setting:?} person={person}"
                );

                // And the question is asked **only** where the rule says it is.
                let asked = questions(&count);
                // **Written out** as well: the question is asked in every cell
                // except the two refusals and the one that is already decided.
                let should_ask = !matches!(
                    (host, setting),
                    (ForwardPolicy::No, _)
                        | (_, ForwardPolicy::No)
                        | (ForwardPolicy::Yes, ForwardPolicy::Yes)
                );
                assert_eq!(
                    asked,
                    usize::from(should_ask),
                    "the person was asked in the wrong cell: host={host:?} \
                     setting={setting:?} person={person}"
                );
            }
        }
    }
}

#[test]
fn the_two_answers_of_a_forwarding_question_are_the_button_and_everything_else() {
    // The panel's buttons are the answer, and **Cancel** is the refusal: the
    // default of every question whose wrong answer costs something.
    let (bridge, mut inbox) = prompt_channel();
    let counter = Arc::new(AtomicUsize::new(0));
    let inside = Arc::clone(&counter);
    let thread = std::thread::spawn(move || {
        for _ in 0..60 {
            if let Some((id, request)) = inbox.poll() {
                inside.fetch_add(1, Ordering::SeqCst);
                assert!(matches!(request, PromptRequest::AgentForward { .. }));
                let _ = FORWARD_AGENT;
                // **Cancel** is the refusal: every button that is not
                // "Forward the agent" refuses.
                inbox.answer(id, PromptReply::Cancelled);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    });
    let decider = BridgeAgentForward::new(bridge, ForwardPolicy::Ask, ForwardPolicy::Ask);
    let forwarded = decider.allow("web-1");
    thread.join().expect("the answerer thread");
    assert!(
        !forwarded,
        "a cancelled question must not forward the agent"
    );
    assert_eq!(questions(&counter), 1);
}
