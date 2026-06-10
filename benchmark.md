# HyperHID Benchmark & Success Criteria

## Vision

Build the fastest, smoothest, open-source cross-platform software KVM.

The goal is not to clone ShareMouse, Input Leap, Barrier, or Synergy.

The goal is to make controlling a second computer feel as close as possible to controlling a local machine.

---

# Problem Statement

Existing software KVM solutions suffer from one or more of:

* Noticeable cursor latency
* Cursor stutter
* Input smoothing
* Polling rate limitations
* Poor macOS experience
* Commercial licensing restrictions
* Difficult setup
* Lack of transparency

Users with high-refresh-rate displays and gaming mice can often perceive input lag and cursor inconsistency.

---

# Core User Story

A developer has:

* Windows laptop
* MacBook
* One mouse
* One keyboard

The user should be able to move between machines with no noticeable disruption.

The experience should feel similar to moving between two monitors connected to the same computer.

---

# V1 Scope

## Included

* Mouse movement
* Mouse buttons
* Keyboard input
* Local network transport
* Automatic machine discovery
* Latency measurement

## Excluded

* Clipboard sharing
* File transfer
* Drag and drop
* USB transport
* Virtual HID devices
* Mobile support
* GUI

---

# Benchmark Categories

## 1. End-to-End Latency

Definition:

Time between:

Mouse movement captured on host machine

and

cursor movement injected on target machine.

### Target

P50 <= 5 ms

P95 <= 10 ms

P99 <= 20 ms

### Stretch Goal

P50 <= 2 ms

P95 <= 5 ms

P99 <= 10 ms

---

## 2. Cursor Smoothness

Definition:

No visible cursor stepping or stuttering during continuous movement.

### Target

Cursor motion visually indistinguishable from local mouse input for normal desktop use.

### Measurement

Frame-to-frame movement consistency.

Movement packets should not be batched unnecessarily.

---

## 3. Polling Rate Support

### Minimum

125 Hz

### Target

500 Hz

### Stretch Goal

1000 Hz

---

## 4. Packet Loss Recovery

### Target

0 user-visible cursor freezes under normal Wi-Fi conditions.

Temporary packet loss should not lock cursor movement.

---

## 5. CPU Usage

### Target

Sender < 1%

Receiver < 1%

Idle < 0.1%

---

## 6. Memory Usage

### Target

Less than 50 MB RAM per agent.

---

## 7. Startup Time

### Target

Ready to receive input in under 2 seconds.

---

## Competitive Benchmark

Compare against:

* ShareMouse
* Input Leap
* Barrier
* Synergy

Measurements:

* Average latency
* P95 latency
* P99 latency
* CPU usage
* Memory usage
* Setup complexity

---

# Architecture Principles

## Principle 1

Measure before optimizing.

No performance claims without benchmarks.

---

## Principle 2

Transport-agnostic design.

Support:

* UDP
* TCP
* USB transport (future)

without changing input logic.

---

## Principle 3

Latency first.

Features are secondary.

Input responsiveness takes priority over clipboard, drag-and-drop, or UI features.

---

## Principle 4

Open Source Forever.

Core functionality remains free and open source.

---

# Milestones

## Milestone 1

Latency Probe

Deliverables:

* Mouse capture
* UDP transport
* Timestamp measurements
* Latency dashboard

Success:

Accurate P50/P95/P99 latency reporting.

---

## Milestone 2

Remote Cursor

Deliverables:

* Cross-machine mouse movement
* Click support

Success:

Cursor can move reliably between machines.

---

## Milestone 3

Keyboard Support

Deliverables:

* Key press forwarding
* Modifier handling

Success:

Single keyboard controls both machines.

---

## Milestone 4

Auto Discovery

Deliverables:

* Zero-config discovery

Success:

Machines detect each other automatically.

---

## Milestone 5

Benchmark Release

Deliverables:

* Publish latency comparisons
* Reproduce benchmark results

Success:

Demonstrably faster or smoother than at least one major competitor.
