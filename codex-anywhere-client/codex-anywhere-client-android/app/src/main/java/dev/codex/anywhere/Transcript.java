package dev.codex.anywhere;

import android.widget.LinearLayout;
import java.util.*;
import java.util.regex.*;
import org.json.*;

/** Match reply activity markers in order, keeping fences and repeated captions intact. */
final class Transcript {
    static final Pattern COMMAND=Pattern.compile("^(?:(?:已运行|正在执行|正在运行|已执行)\\s*(一|[0-9]+)\\s*条命令|(?:Ran|Running) ([0-9]+) commands?)$");
    static int count(String text){
        Matcher m=COMMAND.matcher(text.trim());if(!m.matches())return 0;
        String number=m.group(1)==null?m.group(2):m.group(1);
        try{return "一".equals(number)?1:Integer.parseInt(number);}catch(Exception ignored){return 0;}
    }
    static boolean viewed(String text){
        return text.trim().matches("已查看.*张(?:图片|图像)|(?:Viewed|Inspected) .* images?");
    }
    boolean summary(String line){
        return turn.has("number")&&!turn.isNull("number")&&(commands==null||commands.length()==0)
            &&(line.startsWith("用时 ")||line.startsWith("Worked for "));
    }
    final Chat chat;
    final LinearLayout parent;
    final JSONObject turn;
    final JSONArray files,groups,commands;
    final HashMap<String,JSONObject> byId=new HashMap<>();
    final Set<String> used=new HashSet<>();
    final TreeMap<Integer,JSONArray> inline=new TreeMap<>();
    final int number;
    final String key;
    Transcript(Chat chat,LinearLayout parent,JSONObject turn,int fallback){
        this.chat=chat;this.parent=parent;this.turn=turn;
        number=turn.optInt("number",fallback);key=number+":"+Chat.str(turn,"q").hashCode();
        files=turn.optJSONArray("images");groups=turn.optJSONArray("viewed");commands=turn.optJSONArray("details");
        if(files!=null)for(int i=0;i<files.length();i++){
            JSONObject f=files.optJSONObject(i);if(f!=null)byId.put(f.optString("id"),f);
        }
        JSONArray items=turn.optJSONArray("inline");
        if(items!=null)for(int i=0;i<items.length();i++){
            JSONObject p=items.optJSONObject(i);if(p==null)continue;
            JSONArray row=inline.computeIfAbsent(p.optInt("line"),n->new JSONArray());
            String id=p.optString("id");if(byId.containsKey(id)){used.add(id);row.put(byId.get(id));}
        }
    }
    void showGroup(int i,String fallback){
        JSONObject g=groups==null?null:groups.optJSONObject(i);
        String name=g==null?fallback:g.optString("label",fallback);
        JSONArray batch=new JSONArray();
        if(g!=null){
            JSONArray ids=g.optJSONArray("ids");
            if(ids!=null)for(int j=0;j<ids.length();j++){
                String id=ids.optString(j);
                if(byId.containsKey(id)){used.add(id);batch.put(byId.get(id));}
            }
        }else if(groups==null&&files!=null&&i==0){
            for(int j=0;j<files.length();j++){
                JSONObject f=files.optJSONObject(j);if(f!=null&&used.add(f.optString("id")))batch.put(f);
            }
        }
        chat.activity(parent,"图片和截图",name);
        pictures(batch);
    }
    void pictures(JSONArray batch){
        if(batch.length()==0){
            parent.addView(chat.a.text("图片待同步，请在电脑上显示完整图片",13,chat.a.gray,false));
        }else chat.media(parent,batch,false);
    }
    void group(int i,String fallback){
        JSONArray group=commands==null?null:commands.optJSONArray(i);
        if(group!=null)chat.commandGroup(parent,group,number,i,key+":"+i);
        else if(!turn.isNull("number"))chat.commandGroup(parent,new JSONArray().put(fallback.trim()),number,-1,key+":"+i);
        else chat.activity(parent,"命令",fallback);
    }
    void render(String answer){
        String[] lines=answer.replace("\r","").split("\n",-1);
        int ng=groups==null?0:groups.length(),nc=commands==null?0:commands.length();
        int gi=0,ci=0;boolean hasCommands=false,hasViewed=false;
        String fence=null;
        for(String line:lines){
            if(fence!=null){if(line.startsWith(fence))fence=null;continue;}
            if(line.startsWith("~~~")||line.startsWith("```")){fence=line.substring(0,3);continue;}
            hasCommands|=count(line)>0;hasViewed|=viewed(line);
        }
        if(!hasCommands)while(ci<nc)group(ci++,"命令");
        if(!hasViewed)while(gi<ng)showGroup(gi++,"已查看图片");
        int from=0;fence=null;
        for(int i=0;i<lines.length;i++){
            String line=lines[i];
            if(fence!=null){if(line.startsWith(fence))fence=null;continue;}
            if(inline.containsKey(i)){body(lines,from,i);pictures(inline.remove(i));from=i;}
            if(line.startsWith("~~~")||line.startsWith("```")){fence=line.substring(0,3);continue;}
            if(count(line)>0||viewed(line)||summary(line)){
                body(lines,from,i);
                if(count(line)>0||summary(line))group(ci++,line);else showGroup(gi++,line);
                from=i+1;
            }
        }
        body(lines,from,lines.length);
        for(JSONArray row:inline.values())pictures(row);
        while(ci<nc)group(ci++,"命令");
        while(gi<ng)showGroup(gi++,"已查看图片");
        JSONArray rest=new JSONArray();
        if(files!=null)for(int i=0;i<files.length();i++){
            JSONObject f=files.optJSONObject(i);
            if(f!=null&&used.add(f.optString("id")))rest.put(f);
        }
        chat.media(parent,rest,false);
    }
    void body(String[] lines,int from,int to){
        if(to>from)chat.body(parent,Arrays.copyOfRange(lines,from,to),turn);
    }
}
