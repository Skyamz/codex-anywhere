package dev.codex.anywhere;

// Match the Windows sync_text representation. Only compare this way,
// leave the text being sent intact.
final class Draft {
    static String key(String s) {
        String text=s.replace("\r\n","\n").replace('\r','\n');
        int n=text.length();
        while(n>0 && text.charAt(n-1)=='\n')n--;
        return text.substring(0,n);
    }
}
