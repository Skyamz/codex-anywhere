package dev.codex.anywhere;

import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.regex.*;
import org.json.*;

final class Link {
    private final String key;
    final String origin, host;
    final URL endpoint;
    final boolean tail;
    private final android.content.Context context;
    private static boolean tailIp(int first,int second){
        return first==100 && second>=64 && second<=127;
    }
    static final Pattern LAN=Pattern.compile("http://([0-9]{1,3}(?:\\.[0-9]{1,3}){3}):([1-9][0-9]{0,4})/#([A-Fa-f0-9]{64})");
    Link(String raw) throws IOException { this(raw,null); }
    Link(String raw,android.content.Context app) throws IOException {
        context=app==null?null:app.getApplicationContext();
        Matcher m=LAN.matcher(raw==null?"":raw.trim());
        if(!m.matches()) throw new IOException("请使用完整的局域网或 Tailscale 配对链接");
        host=m.group(1);
        String[] parts=host.split("\\.");
        int[] a=new int[4];
        for(int i=0;i<4;i++){
            a[i]=Integer.parseInt(parts[i]);
            if(a[i]>255||!Integer.toString(a[i]).equals(parts[i])) throw new IOException("IP 地址无效");
        }
        tail=tailIp(a[0],a[1]);
        if(!(tail||a[0]==10||a[0]==192&&a[1]==168||a[0]==172&&a[1]>=16&&a[1]<32)
                ||Integer.parseInt(m.group(2))>65535) throw new IOException("仅支持局域网或 Tailscale 地址");
        key=m.group(3);
        origin="http://"+host+":"+m.group(2);
        endpoint=new URL(origin+"/api");
    }
    String pairing(){return origin+"/#"+key;}
    static final class Failure extends IOException {
        final int code;
        Failure(int code,String why){super(why);this.code=code;}
    }
    JSONObject post(JSONObject payload) throws Exception{
        return (JSONObject)exchange(payload,false);
    }
    byte[] media(String id)throws Exception{
        Object result=exchange(obj("op","media","id",id,"raw",true),true);
        if(result instanceof byte[])return (byte[])result;
        return android.util.Base64.decode(((JSONObject)result).getString("data"),android.util.Base64.DEFAULT);
    }
    // Never send the pairing token over a carrier's overlapping address space.
    private HttpURLConnection open() throws IOException {
        if(!tail)return (HttpURLConnection)endpoint.openConnection(Proxy.NO_PROXY);
        if(context==null)throw new IOException("请先连接 Tailscale");
        android.net.ConnectivityManager cm=context.getSystemService(android.net.ConnectivityManager.class);
        android.net.Network vpn=cm.getActiveNetwork();
        if(vpn!=null){
            android.net.NetworkCapabilities caps=cm.getNetworkCapabilities(vpn);
            android.net.LinkProperties props=cm.getLinkProperties(vpn);
            if(caps!=null && caps.hasTransport(android.net.NetworkCapabilities.TRANSPORT_VPN) && props!=null){
                boolean local=false;
                for(android.net.LinkAddress ip:props.getLinkAddresses()){
                    byte[] bytes=ip.getAddress().getAddress();
                    if(bytes.length==4 && tailIp(bytes[0]&255,bytes[1]&255))local=true;
                }
                InetAddress dest=InetAddress.getByName(host);
                if(local)for(android.net.RouteInfo route:props.getRoutes()){
                    if(route.matches(dest))return (HttpURLConnection)vpn.openConnection(endpoint,Proxy.NO_PROXY);
                }
            }
        }
        throw new IOException("请检查 Tailscale 连接和目标设备路由");
    }
    private Object exchange(JSONObject payload,boolean file) throws Exception{
        HttpURLConnection c=open();
        try{
            c.setConnectTimeout(3200);c.setReadTimeout(payload.optString("op").equals("read")?8000:payload.optString("op").equals("history")?183000:24000);
            c.setInstanceFollowRedirects(false);
            c.setRequestMethod("POST");c.setUseCaches(false);c.setDoOutput(true);
            c.setRequestProperty("Authorization","Bearer "+key);
            c.setRequestProperty("Content-Type","application/json; charset=utf-8");
            byte[] body=payload.toString().getBytes(StandardCharsets.UTF_8);
            c.setFixedLengthStreamingMode(body.length);
            try(OutputStream out=c.getOutputStream()){out.write(body);}
            int status=c.getResponseCode();
            if(status==401)throw new Failure(401,"配对已失效，请重新扫码");
            if(status>=300&&status<400)throw new Failure(status,"拒绝重定向，请核对配对地址");
            JSONObject result=new JSONObject();
            try(InputStream input=status==200?c.getInputStream():c.getErrorStream()){
                if(input!=null){
                    if(file&&status==200&&"application/octet-stream".equalsIgnoreCase(c.getContentType())){
                        long length=c.getContentLengthLong();
                        if(length<1||length>12L*1024*1024)throw new IOException("文件大小无效");
                        byte[] raw=new byte[(int)length];
                        new DataInputStream(input).readFully(raw);
                        return raw;
                    }
                    ByteArrayOutputStream bytes=new ByteArrayOutputStream();
                    byte[] tmp=new byte[16384];int n;
                    while((n=input.read(tmp))!=-1){
                        if(bytes.size()+n>24*1024*1024)throw new IOException("数据过大");
                        bytes.write(tmp,0,n);
                    }
                    try{result=new JSONObject(bytes.toString("UTF-8"));}catch(JSONException invalid){
                        if(status==200)throw new Failure(status,"主机返回格式无效");
                    }
                }
            }
            if(status!=200)throw new Failure(status,result.optString("error","主机响应 "+status));
            return result;
        }finally{c.disconnect();}
    }
    static JSONObject obj(Object... values){
        JSONObject o=new JSONObject();
        try{for(int i=0;i<values.length;i+=2)o.put((String)values[i],values[i+1]);}
        catch(JSONException e){throw new IllegalArgumentException(e);}
        return o;
    }
}
