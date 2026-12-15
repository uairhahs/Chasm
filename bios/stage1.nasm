; SPDX-License-Identifier: GPL-3.0-or-later
;
; Chasm's BIOS stage 1: the boot code in a disk's MBR, laid out as GRUB's
; boot.img is. The BIOS loads this sector at 0000:7C00 with the boot drive
; in DL. It reads stage 2, OpenDuet's UEFI environment, as raw sectors
; from where install-chasm wrote them (a GPT disk's BIOS boot partition,
; or an MBR disk's gap before its first partition), so no filesystem is
; read until OpenDuet's own FAT driver runs. Stage 2 is loaded and entered
; as OpenDuet's boot1f32 enters it: at 2000:0200, boot drive in DL.
;
; Only the first 440 bytes are code: the disk signature, partition table
; and boot signature after them belong to the disk and are never written.
;
;   nasm -f bin -o stage1.bin stage1.nasm

bits 16
org 0x7c00

STAGE2_SEG      equ 0x2000
STAGE2_OFF      equ 0x0200
MAX_SECTORS     equ 960             ; 480 KiB, as boot1f32 allows
CHUNK           equ 64              ; sectors per read: 32 KiB
BOOT1_MAGIC     equ 0xe000 + 510    ; see below

start:
    jmp short main
    nop
magic:
    db "CHASM1"                     ; offset 3: install-chasm recognises its own code
    times 0x10 - ($ - $$) db 0
stage2_lba:
    dq 0                            ; offset 0x10: patched by install-chasm
stage2_sectors:
    dw 0                            ; offset 0x18: patched by install-chasm

main:
    cli
    xor ax, ax
    mov ds, ax
    mov es, ax
    mov ss, ax
    mov sp, 0x7c00
    sti
    cld
    jmp 0:.here                     ; some BIOSes enter at 07C0:0000
.here:
    mov [drive], dl

    ; OpenDuet checks for boot1f32's copy at 0000:E000 to tell which volume
    ; it started from. There is none here: clear its magic, so OpenDuet
    ; looks on every volume for EFI\OC\OpenCore.efi instead of trusting
    ; whatever the BIOS left in that memory.
    mov word [BOOT1_MAGIC], 0

    mov ah, 0x41                    ; INT 13h extensions present?
    mov bx, 0x55aa
    int 0x13
    jc no_lba
    cmp bx, 0xaa55
    jne no_lba

    mov cx, [stage2_sectors]
    test cx, cx
    jz not_installed
    cmp cx, MAX_SECTORS
    ja not_installed
    mov eax, [stage2_lba]
    mov [dap_lba], eax
    mov eax, [stage2_lba + 4]
    mov [dap_lba + 4], eax
    mov word [dap_seg], STAGE2_SEG + STAGE2_OFF / 16

.read:
    mov ax, cx
    cmp ax, CHUNK
    jbe .count
    mov ax, CHUNK
.count:
    mov [dap_count], ax
    push cx
    push ax
    mov si, dap
    mov dl, [drive]
    mov ah, 0x42                    ; extended read
    int 0x13
    pop ax
    pop cx
    jc read_failed
    sub cx, ax
    movzx ebx, ax
    add [dap_lba], ebx
    adc dword [dap_lba + 4], 0
    shl ax, 5                       ; sectors * 512 / 16: paragraphs
    add [dap_seg], ax
    test cx, cx
    jnz .read

    mov dl, [drive]
    jmp STAGE2_SEG:STAGE2_OFF

no_lba:
    mov si, msg_lba
    jmp fail
read_failed:
    mov si, msg_read
    jmp fail
not_installed:
    mov si, msg_missing
fail:
    push si
    mov si, msg_prefix
    call print
    pop si
    call print
.halt:
    hlt
    jmp .halt

print:
    lodsb
    test al, al
    jz .done
    mov ah, 0x0e
    mov bx, 7
    int 0x10
    jmp print
.done:
    ret

dap:                                ; INT 13h AH=42h disk address packet
    db 16, 0
dap_count:
    dw 0
    dw 0                            ; offset
dap_seg:
    dw 0
dap_lba:
    dq 0
drive:
    db 0

msg_prefix:  db "Chasm stage 1: ", 0
msg_lba:     db "the BIOS can't read by LBA", 0
msg_read:    db "disk read failed", 0
msg_missing: db "stage 2 not installed", 0

%if ($ - $$) > 440
%error "stage 1 is over 440 bytes"
%endif
    times 440 - ($ - $$) db 0
