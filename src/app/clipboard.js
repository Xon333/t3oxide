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
        throw new Error('Clipboard TIFF dimensions exceed the conversion limit');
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
    const board = argv[1] ? $.NSPasteboard.pasteboardWithName(argv[1]) : $.NSPasteboard.generalPasteboard;
    const change = board.changeCount;
    const types = ObjC.deepUnwrap(board.types) || [];
    if (types.some(type =>
        $.UTTypeConformsTo($(type), $('public.text')) ||
        $.UTTypeConformsTo($(type), $('public.url')) ||
        ['NSStringPboardType', 'com.apple.flat-rtfd', 'com.apple.rtfd', 'com.apple.webarchive'].includes(type)
    )) return;

    const type = ['public.png', 'public.jpeg', 'com.compuserve.gif', 'org.webmproject.webp',
        'public.webp', 'public.tiff'].find(type => types.includes(type));
    if (!type) return;
    let data = board.dataForType(type);
    if (data.isNil() || data.length === 0 || board.changeCount !== change) return;
    if (type === 'public.tiff') {
        if (data.length > 64 * 1024 * 1024) throw new Error('Clipboard TIFF exceeds the conversion limit');
        data = tiffAsPng(data);
    }
    if (data.length > limit) throw new Error('Image exceeds 10 MiB');
    if (board.changeCount === change) $.NSFileHandle.fileHandleWithStandardOutput.writeData(data);
}
