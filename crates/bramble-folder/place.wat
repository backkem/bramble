;; A place for data in an app, as a component: `size` and `read`. The module `$data` is only a memory with the bytes in it
;; from 16 on, and their number. An empty one is here; it is found by its section and the name after it, and the
;; one with the bytes put where it was (src/place.rs). Whoever makes a template writes that name for PLACE.
(component
  (core module $data
    (@custom "plain-data" "PLACE")
    (memory (export "memory") 1)
    (func (export "size") (result i32) (i32.const 0)))
  (core instance $data (instantiate $data))
  (alias core export $data "memory" (core memory $memory))
  (core module $read
    (import "data" "memory" (memory 1))
    (import "data" "size" (func $size (result i32)))
    ;; What is asked for past the end is not there: fewer bytes come back. A list is told by its place and length.
    (func (export "read") (param $at i32) (param $n i32) (result i32)
      (local $left i32)
      (if (i32.gt_u (local.get $at) (call $size)) (then (local.set $at (call $size))))
      (local.set $left (i32.sub (call $size) (local.get $at)))
      (i32.store (i32.const 0) (i32.add (i32.const 16) (local.get $at)))
      (i32.store (i32.const 4)
        (select (local.get $n) (local.get $left) (i32.lt_u (local.get $n) (local.get $left))))
      (i32.const 0)))
  (core instance $read (instantiate $read (with "data" (instance $data))))
  (func (export "size") (result u32) (canon lift (core func $data "size")))
  (func (export "read") (param "at" u32) (param "n" u32) (result (list u8))
    (canon lift (core func $read "read") (memory $memory))))
