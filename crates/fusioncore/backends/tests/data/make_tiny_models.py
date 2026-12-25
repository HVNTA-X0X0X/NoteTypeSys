"""Build the tiny ONNX graphs used by tests/onnx_runtime.rs. usage: make_tiny_models.py <dir>

`tiny_decoder_merged.onnx` has the interface of an Optimum merged decoder: with the cache branch
on it sees one token plus the cache, and returns empty cross-attention tensors like the real ones.
The next token is (sum of all tokens so far + sum of the encoder states) mod 7, so a decoder that
loses any part of its cache produces a different sequence."""
import sys
import numpy as np
import onnx
from onnx import TensorProto as T, helper as h, numpy_helper as nh

F, I = T.FLOAT, T.INT64
c = lambda name, v, t: nh.from_array(np.array(v, dtype=t), name)
n = h.make_node

then = h.make_graph(  # cache branch: cross-attention sum comes from the cache
    [n("ReduceSum", ["past_key_values.0.encoder.key", "axes"], ["t_enc"], keepdims=0),
     n("Slice", ["past_key_values.0.encoder.key", "zero", "zero", "two"], ["t_empty"])],
    "cached", [], [h.make_tensor_value_info("t_enc", F, [1]), h.make_tensor_value_info("t_empty", F, [1, 1, "q", 1])])
els = h.make_graph(
    [n("Reshape", ["encoder_hidden_states", "enc_shape"], ["e_kv"]),
     n("ReduceSum", ["encoder_hidden_states", "hidden_axes"], ["e_enc"], keepdims=0)],
    "first", [], [h.make_tensor_value_info("e_enc", F, [1]), h.make_tensor_value_info("e_kv", F, [1, 1, "q", 1])])
nodes = [
    n("Cast", ["input_ids"], ["ids_f"], to=F),
    n("Reshape", ["ids_f", "kv_shape"], ["new_kv"]),
    n("Concat", ["past_key_values.0.decoder.key", "new_kv"], ["present.0.decoder.key"], axis=2),
    n("ReduceSum", ["present.0.decoder.key", "axes"], ["dec_sum"], keepdims=0),
    n("Squeeze", ["use_cache_branch"], ["flag"]),
    n("If", ["flag"], ["enc_sum", "present.0.encoder.key"], then_branch=then, else_branch=els),
    n("Add", ["dec_sum", "enc_sum"], ["total"]),
    n("Mod", ["total", "seven"], ["next"], fmod=1),
    n("Unsqueeze", ["next", "hidden_axis1"], ["next_u"]),
    n("Sub", ["classes", "next_u"], ["d"]),
    n("Mul", ["d", "d"], ["d2"]),
    n("Neg", ["d2"], ["neg"]),
    n("Reshape", ["neg", "logit_shape"], ["logits"]),
]
inits = [c("axes", [1, 2, 3], np.int64), c("hidden_axes", [1, 2], np.int64), c("hidden_axis1", [1], np.int64),
         c("kv_shape", [1, 1, -1, 1], np.int64), c("enc_shape", [1, 1, -1, 1], np.int64),
         c("zero", [0], np.int64), c("two", [2], np.int64), c("seven", 7.0, np.float32),
         c("classes", [list(range(7))], np.float32), c("logit_shape", [1, 1, 7], np.int64)]
vi = h.make_tensor_value_info
kv = [1, 1, "len", 1]
g = h.make_graph(nodes, "tiny_decoder",
    [vi("input_ids", I, [1, "ids"]), vi("encoder_hidden_states", F, [1, "enc", 2]),
     vi("past_key_values.0.decoder.key", F, kv), vi("past_key_values.0.encoder.key", F, kv),
     vi("use_cache_branch", T.BOOL, [1])],
    [vi("logits", F, [1, 1, 7]), vi("present.0.decoder.key", F, [1, 1, "p", 1]), vi("present.0.encoder.key", F, [1, 1, "q", 1])], inits)
m = h.make_model(g, opset_imports=[h.make_opsetid("", 17)], ir_version=8)
onnx.checker.check_model(m)
onnx.save(m, sys.argv[1] + "/tiny_decoder_merged.onnx")

# One-file image-to-token graph with integer output, like PP-FormulaNet.
g = h.make_graph([n("ReduceMin", ["x"], ["lo"], keepdims=0), n("Cast", ["lo"], ["lo_i"], to=I),
                  n("Reshape", ["lo_i", "one"], ["a"]), n("Mul", ["a", "nil"], ["z"]), n("Add", ["z", "ids"], ["flat"]),
                  n("Reshape", ["flat", "out_shape"], ["tokens"])],
    "tiny_formula", [vi("x", F, [1, 1, 32, 32])], [vi("tokens", I, [1, 5])],
    [c("one", [1], np.int64), c("nil", [0], np.int64), c("ids", [0, 3, 4, 2, 2], np.int64), c("out_shape", [1, 5], np.int64)])
m = h.make_model(g, opset_imports=[h.make_opsetid("", 17)], ir_version=8)
onnx.checker.check_model(m)
onnx.save(m, sys.argv[1] + "/tiny_formula.onnx")
