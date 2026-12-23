package io.github.gazuua.pcapprove;

import org.json.JSONArray;
import org.json.JSONObject;

/** PC 가 마지막으로 준 상태: 승인할 것 (PC 와 폰에 하나씩) · 기록 · 등록된 폰 번호 */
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

    /** 지금 승인할 것들 { code, body, until } · 시간이 지난 것은 뺀다 (until 0 = 제한 없음) */
    static JSONArray opens() {
        JSONArray a = last.optJSONArray("opens"), out = new JSONArray();
        for (int i = 0; a != null && i < a.length(); i++) {
            JSONObject o = a.optJSONObject(i);
            long until = o == null ? -1 : o.optLong("until");
            if (until == 0 || until > System.currentTimeMillis()) out.put(o);
        }
        return out;
    }

    /** 내가 직접 할 일 { code, body } */
    static JSONObject hand() {
        return last.optJSONObject("hand");
    }

    static JSONObject open(String code) {
        JSONArray a = opens();
        for (int i = 0; i < a.length(); i++) if (a.optJSONObject(i).optString("code").equals(code)) return a.optJSONObject(i);
        return null;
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
