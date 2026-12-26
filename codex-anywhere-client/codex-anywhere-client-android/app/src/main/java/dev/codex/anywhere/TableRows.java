package dev.codex.anywhere;

import java.util.ArrayList;

/** Only split unescaped Markdown pipes outside inline code. */
final class TableRows {
    static String[] split(String text){
        String line=text.trim();
        ArrayList<String> cells=new ArrayList<>();
        StringBuilder current=new StringBuilder();
        boolean code=false,ended=false;
        for(int i=line.startsWith("|")?1:0;i<line.length();i++){
            char c=line.charAt(i);
            ended=false;
            if(c=='\\'&&i+1<line.length()&&line.charAt(i+1)=='|'){
                current.append('|');i++;continue;
            }
            if(c==96)code=!code;
            if(c=='|'&&!code){
                cells.add(current.toString().trim());current.setLength(0);ended=true;
            }else current.append(c);
        }
        if(!ended)cells.add(current.toString().trim());
        return cells.toArray(new String[0]);
    }
    static boolean divider(String[] cells){
        if(cells.length<2)return false;
        for(String c:cells)if(!c.matches(":?-{3,}:?"))return false;
        return true;
    }
    static boolean starts(String[] lines,int i){
        String line=lines[i].trim();
        if(line.indexOf('|')<0||line.contains("\t"))return false;
        String[] cells=split(line);if(cells.length<2)return false;
        if(line.startsWith("|")&&line.endsWith("|"))return true;
        if(i+1>=lines.length)return false;
        String[] next=split(lines[i+1]);
        return cells.length==next.length&&divider(next);
    }
}
