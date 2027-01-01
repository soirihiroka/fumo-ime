/* One-time dictionary DATA export using the pinned upstream reader.
 * This development tool is never linked into ime-engine or the Android app.
 * OpenWnn interfaces/data: Copyright 2008-2012 OMRON SOFTWARE, Apache-2.0. */
#include "nj_lib.h"
#include "nj_ext.h"
#include "nj_dic.h"
#include <stdio.h>
#include <string.h>

extern NJ_UINT8 *dic_data[];
extern NJ_UINT8 dic_type[];
extern NJ_UINT8 *con_data[];
extern int export_has_prefix(NJ_DIC_HANDLE, NJ_CHAR *, int);
extern int export_alphabet(NJ_DIC_HANDLE, NJ_CHAR *);

static void hex_text(NJ_CHAR *text) {
    for (int i = 0; text[i] != 0; ++i) {
        unsigned char *bytes = (unsigned char *)&text[i];
        printf("%02x%02x", bytes[0], bytes[1]);
    }
}

static void emit_words(NJ_CLASS *engine, NJ_DIC_SET *dictionaries, int dictionary, NJ_CHAR *key, int operation) {
    NJ_CHARSET charset = {0};
    NJ_CURSOR cursor = {0};
    cursor.cond.operation = operation;
    cursor.cond.mode = operation == 0 ? NJ_CUR_MODE_FREQ : NJ_CUR_MODE_YOMI;
    cursor.cond.ds = dictionaries;
    cursor.cond.yomi = key;
    cursor.cond.charset = &charset;
    int found = njx_search_word(engine, &cursor);
    NJ_RESULT result;
    while (found > 0 && njx_get_word(engine, &cursor, &result) > 0) {
        NJ_CHAR reading[NJ_MAX_LEN + 1] = {0};
        NJ_CHAR text[NJ_MAX_RESULT_LEN + 1] = {0};
        if (njx_get_stroke(engine, &result, reading, sizeof(reading)) < 0 ||
            njx_get_candidate(engine, &result, text, sizeof(text)) < 0) continue;
        printf("W\t%d\t", dictionary); hex_text(reading); putchar('\t'); hex_text(text);
        printf("\t%u\t%u\t%u\n", result.word.stem.hindo,
               NJ_GET_FPOS_FROM_STEM(&result.word), NJ_GET_BPOS_FROM_STEM(&result.word));
    }
}

static void traverse(NJ_CLASS *engine, NJ_DIC_SET *dictionaries, int dictionary,
                     NJ_CHAR *key, int length, NJ_CHAR *alphabet, int count) {
    if (length >= NJ_MAX_LEN) return;
    for (int i = 0; i < count; ++i) {
        if (!alphabet[i]) continue;
        key[length] = alphabet[i]; key[length + 1] = 0;
        if (!export_has_prefix(dic_data[dictionary], key, length + 1)) continue;
        emit_words(engine, dictionaries, dictionary, key, NJ_CUR_OP_COMP);
        traverse(engine, dictionaries, dictionary, key, length + 1, alphabet, count);
    }
    key[length] = 0;
}

int main(void) {
    static NJ_CLASS engine;
    static NJ_DIC_SET dictionaries;
    static NJ_SEARCH_CACHE caches[NJ_MAX_DIC];
    static NJ_CHARSET charset;
    if (njx_init(&engine) < 0) return 1;
    for (int dictionary = 0; dictionary < NJ_MAX_DIC; ++dictionary) {
        if (!dic_data[dictionary]) continue;
        memset(&dictionaries, 0, sizeof(dictionaries));
        dictionaries.rHandle[0] = con_data[0];
        dictionaries.dic[dictionary].type = dic_type[dictionary];
        dictionaries.dic[dictionary].handle = dic_data[dictionary];
        dictionaries.dic[dictionary].srhCache = &caches[dictionary];
        dictionaries.dic[dictionary].dic_freq[0].base = 0;
        dictionaries.dic[dictionary].dic_freq[0].high = 1000;
        memcpy(&engine.dic_set, &dictionaries, sizeof(dictionaries));
        if (dictionary == 5 || dictionary == 6) {
            NJ_CHAR alphabet[1024] = {0}, key[NJ_MAX_LEN + 1] = {0};
            int count = export_alphabet(dic_data[dictionary], alphabet);
            if (count > 1024) return 4;
            traverse(&engine, &dictionaries, dictionary, key, 0, alphabet, count);
            continue;
        }
        for (unsigned first = 0; first <= 0xffff; ++first) {
        NJ_CHAR prefix[2] = {0};
        ((unsigned char *)&prefix[0])[0] = first >> 8;
        ((unsigned char *)&prefix[0])[1] = first & 0xff;
        NJ_CURSOR cursor = {0};
        cursor.cond.operation = 1;
        cursor.cond.mode = dictionary == 3 ? NJ_CUR_MODE_FREQ : NJ_CUR_MODE_YOMI;
        cursor.cond.ds = &dictionaries;
        cursor.cond.yomi = prefix;
        cursor.cond.charset = &charset;
        int found = njx_search_word(&engine, &cursor);
        if (found < 0) { fprintf(stderr, "dictionary %d prefix %x search error %d\n", dictionary, first, found); return 2; }
        NJ_RESULT result;
        while (found > 0 && njx_get_word(&engine, &cursor, &result) > 0) {
            NJ_CHAR reading[NJ_MAX_LEN + 1] = {0};
            NJ_CHAR text[NJ_MAX_RESULT_LEN + 1] = {0};
            if (njx_get_stroke(&engine, &result, reading, sizeof(reading)) < 0 ||
                njx_get_candidate(&engine, &result, text, sizeof(text)) < 0) return 3;
            printf("W\t%d\t", dictionary); hex_text(reading); putchar('\t'); hex_text(text);
            printf("\t%u\t%u\t%u\n", result.word.stem.hindo,
                   NJ_GET_FPOS_FROM_STEM(&result.word), NJ_GET_BPOS_FROM_STEM(&result.word));
        }
        }
    }
    NJ_UINT16 left = 0, right = 0;
    njd_r_get_count(con_data[0], &left, &right);
    for (int l = 1; l <= left; ++l) {
        NJ_UINT8 *connections;
        njd_r_get_connect(con_data[0], l, NJ_RULE_TYPE_FTOB, &connections);
        for (int r = 0; r < right; ++r) {
            if (connections[r / 8] & (0x80 >> (r % 8))) printf("C\t%d\t%d\n", l, r + 1);
        }
    }
    return 0;
}
