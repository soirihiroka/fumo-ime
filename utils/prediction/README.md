# Predictor conversion provenance

`convert.py` is adapted from RWKV/rwkv.cpp commit
`14663c83b6aba4885a47c1fba91204efc74a49d3`,
`python/convert_pytorch_to_ggml.py`, under its MIT license. Local changes cover formatting, the command example and the layer index variable. The license notice is
retained in `../../ime-engine/licenses/RWKV-cpp-LICENSE`. Runtime source and
GGML provenance are in `../../android/ime-bridge/src/main/cpp/rwkv/FUMO-PROVENANCE.txt`.

Run `python3 utils/setup_prediction.py --device SERIAL` from the repository
root to download pinned Apache-2.0 RWKV7 g1d 0.1B weights, verify hashes,
convert/quantize to Q5_1, prepare the byte tokenizer, and install into the debug
app's private no-backup storage. Generated models and conversion environments
stay under the ignored root `models/prediction/` directory. The model is optional;
its absence retains the existing dictionary prediction engine.
