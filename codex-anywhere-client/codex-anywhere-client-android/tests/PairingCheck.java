package dev.codex.anywhere;
import com.google.zxing.*;
import com.google.zxing.common.*;
import com.google.zxing.qrcode.*;
import java.io.IOException;
public class PairingCheck {
    public static void main(String[] args) throws Exception {
        String token=new String(new char[64]).replace('\0','a');
        String url="http://192.168.10.7:41000/#"+token;
        int n=480;
        BitMatrix b=new QRCodeWriter().encode(url,BarcodeFormat.QR_CODE,n,n);
        byte[] y=new byte[n*n];
        for(int i=0;i<y.length;i++)y[i]=(byte)(b.get(i%n,i/n)?0:255);
        LuminanceSource source=new PlanarYUVLuminanceSource(y,n,n,0,0,n,n,false);
        Result r=new QRCodeReader().decode(new BinaryBitmap(new HybridBinarizer(source)));
        if(!new Link(r.getText()).pairing().equals(url))throw new AssertionError();
        for(String ip:new String[]{"100.64.0.1","100.127.254.1"}){
            Link t=new Link(url.replace("192.168.10.7",ip));
            if(!t.tail||!new Link(t.pairing()).tail)throw new AssertionError();
        }
        for(String invalid:new String[]{url.replace("192.168","100.63"),url.replace("192.168","100.128"),url.replace("192.168","192.167"),url.replace("192.168","172.32"),url.replace("192.168","010.168"),url.replace("41000","65536"),url.substring(1),url+"a"}) {
            try{new Link(invalid);throw new AssertionError();}catch(IOException ok){}
        }
        System.out.println("QR and pairing validation OK");
    }
}
