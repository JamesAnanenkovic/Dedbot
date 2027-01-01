; DEDBOT assembly helper: population count.
;
; uint64_t dedbot_popcount(uint64_t x)
;
; System V AMD64 ABI:
;   - argument x is passed in rdi
;   - result is returned in rax
;   - no callee-saved registers (rbx, rbp, r12-r15) are modified
;   - no stack is used
;
; The POPCNT instruction is part of SSE4.2 / ABM. This file is only assembled
; when the `asm` Cargo feature is enabled, so the default build remains portable
; and does not depend on the instruction being present.

global dedbot_popcount

section .text
dedbot_popcount:
    popcnt rax, rdi
    ret
