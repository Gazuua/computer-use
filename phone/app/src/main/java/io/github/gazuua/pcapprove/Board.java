package io.github.gazuua.pcapprove;

import org.json.JSONArray;
import org.json.JSONObject;

/** PC 가 마지막으로 준 상태: 승인할 것 하나 · 기록 · 등록된 폰 번호 */
final class Board {
    private Board() {}

    private static volatile JSONObject last = new JSONObject();

    static void set(JSONObject j) {
        last = j;
    }

    static JSONObject get() {
        return last;
    }

    static String phone() {
        return last.optString("phone", "");
    }

    /** 지금 승인할 것 { code, body, until } · 없거나 시간이 지났으면 null (until 0 = 제한 없음) */
    static JSONObject open() {
        JSONObject o = last.optJSONObject("open");
        if (o == null) return null;
        long until = o.optLong("until");
        return until == 0 || until > System.currentTimeMillis() ? o : null;
    }

    /** 내가 직접 할 일 { code, body } */
    static JSONObject hand() {
        return last.optJSONObject("hand");
    }

    static JSONObject open(String code) {
        JSONObject o = open();
        return o != null && o.optString("code").equals(code) ? o : null;
    }

    /** 서명할 글 그대로에서 보여 줄 것을 꺼낸다 (따로 받은 글을 믿지 않는다) */
    static JSONObject body(JSONObject open) {
        try {
            return new JSONObject(open.getString("body"));
        } catch (Exception e) {
            return new JSONObject();
        }
    }

    static String facts(JSONObject body, String sep) {
        JSONArray a = body.optJSONArray("facts");
        StringBuilder sb = new StringBuilder();
        for (int i = 0; a != null && i < a.length(); i++) sb.append(i > 0 ? sep : "").append(a.optString(i));
        return sb.toString();
    }

    static int factCount(JSONObject body) {
        JSONArray a = body.optJSONArray("facts");
        return a == null ? 0 : a.length();
    }
}
