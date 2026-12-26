package dev.codex.anywhere;
public class DraftCheck {
    public static void main(String[] args) {
        if(!Draft.key("\n").isEmpty() || !Draft.key("中文\r\n第二行\n").equals("中文\n第二行")
            || Draft.key("x ").equals("x") || Draft.key("另一条").equals("x"))throw new AssertionError();
        System.out.println("draft checks OK");
    }
}
