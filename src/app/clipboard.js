ObjC.import('AppKit');
ObjC.import('CoreServices');
ObjC.import('ImageIO');

function tiffAsPng(data) {
    const source = $.CGImageSourceCreateWithData(data, null);
    if (!source || ObjC.unwrap(ObjC.castRefToObject($.CGImageSourceGetType(source))) !== 'public.tiff') {
        throw new Error('Invalid clipboard TIFF');
    }
    const info = ObjC.castRefToObject($.CGImageSourceCopyPropertiesAtIndex(source, 0, null));
    const width = info.objectForKey('PixelWidth').doubleValue;
    const height = info.objectForKey('PixelHeight').doubleValue;
    // Bound the decode as well as the encoded bytes.
    if (!(width > 0 && height > 0 && width * height <= 16 * 1024 * 1024)) {
        throw new Error('Clipboard TIFF dimensions exceed the conversion limit. Use Attach image (Ctrl+G).');
    }
    const image = $.CGImageSourceCreateImageAtIndex(source, 0, null);
    if (!image) throw new Error('Invalid clipboard TIFF');
    const png = $.NSMutableData.data;
    const destination = $.CGImageDestinationCreateWithData(png, $('public.png'), 1, null);
    $.CGImageDestinationAddImage(destination, image, null);
    if (!$.CGImageDestinationFinalize(destination)) throw new Error('Could not convert clipboard TIFF');
    return png;
}

function run(argv) {
    const limit = Number(argv[0]);
    const change = argv[1];
    const board = argv[2] ? $.NSPasteboard.pasteboardWithName(argv[2]) : $.NSPasteboard.generalPasteboard;
    function verifyChangeCount() {
        if (String(board.changeCount) !== change) throw new Error('Clipboard changed. Paste the image again.');
    }

    verifyChangeCount();
    const types = ObjC.deepUnwrap(board.types) || [];
    verifyChangeCount();
    if (types.some(type =>
        $.UTTypeConformsTo($(type), $('public.text')) ||
        $.UTTypeConformsTo($(type), $('public.url')) ||
        ['NSStringPboardType', 'com.apple.flat-rtfd', 'com.apple.rtfd', 'com.apple.webarchive'].includes(type)
    )) return;

    const type = ['public.png', 'public.jpeg', 'com.compuserve.gif', 'org.webmproject.webp',
        'public.webp', 'public.tiff'].find(type => types.includes(type));
    if (!type) return;
    let data = board.dataForType(type);
    verifyChangeCount();
    if (data.isNil() || Number(data.length) === 0) return;
    if (data.length > limit) throw new Error('Clipboard image exceeds 10 MiB. Use Attach image (Ctrl+G).');
    if (type === 'public.tiff') {
        data = tiffAsPng(data);
        if (data.length > limit) throw new Error('Converted PNG exceeds 10 MiB. Use Attach image (Ctrl+G).');
    }
    verifyChangeCount();
    $.NSFileHandle.fileHandleWithStandardOutput.writeData(data);
}
